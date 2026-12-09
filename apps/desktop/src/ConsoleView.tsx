import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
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
  RotateCcw,
  ShieldCheck,
  QrCode,
  Copy,
  KeyRound,
  Pencil,
  WifiOff,
  Minus,
} from "lucide-react";
import type {
  ClipHistoryItem,
  KeymapMode,
  MouseMode,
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
  DisplayMode,
  RouteCandidate,
  RouteKind,
} from "./types";
import LiquidTabs from "./components/LiquidTabs";
import FastDeskLogo from "./components/FastDeskLogo";
import {
  ACCENT_PRESETS,
  normalizeAccent,
  readableAccentFg,
  resolveAccentHex,
} from "./theme";

interface ConsoleViewProps {
  localOs?: string;
  themeMode: ThemeMode;
  resolvedTheme: "light" | "dark";
  onChangeTheme: (next: ThemeMode) => void;
  accentColor: string;
  onChangeAccent: (next: string) => void;
}

type DrawerKind = null | "settings" | "files" | "clipboard" | "ports" | "workspace" | "update";
type SettingsTab = "stream" | "appearance" | "input" | "host" | "network";
type ChromaSubsampling = "444" | "420";
type ColorBitDepth = "auto" | "10" | "8";

const STREAM_PREFS_KEY = "fastdesk_stream_prefs_v1";

function usesVirtualDisplay(mode: DisplayMode): boolean {
  return mode === "super_screen" || mode === "virtual_extended";
}

function hidesPhysicalDisplays(mode: DisplayMode): boolean {
  return mode === "super_screen" || mode === "physical_privacy";
}

function displayModeShortLabel(mode: DisplayMode): string {
  switch (mode) {
    case "super_screen":
      return "超级屏";
    case "virtual_extended":
      return "虚拟扩展屏";
    case "physical":
    case "physical_privacy":
      return "物理屏";
  }
}

function loadSavedStreamPrefs(): Partial<{
  preset: QualityPreset;
  fpsOption: number;
  chromaSubsampling: ChromaSubsampling;
  colorBitDepth: ColorBitDepth;
  resOption: string;
  dpiOption: number;
  bitrateOption: number;
  mouseMode: MouseMode;
  keymapMode: KeymapMode;
  displayMode: DisplayMode;
  virtualDisplay: boolean;
  privacyScreen: boolean;
}> {
  try {
    const raw = localStorage.getItem(STREAM_PREFS_KEY);
    return raw ? JSON.parse(raw) : {};
  } catch {
    return {};
  }
}

function composeChromaProfile(
  subsampling: ChromaSubsampling,
  bitDepth: ColorBitDepth
): string {
  if (bitDepth === "10") return subsampling === "444" ? "444_10" : "420_10";
  if (bitDepth === "8") return subsampling === "444" ? "444_8" : "420_8";
  return "auto";
}

function parseChromaProfile(
  raw?: string | null
): { sub?: ChromaSubsampling; depth: ColorBitDepth } {
  switch ((raw ?? "").trim().toLowerCase()) {
    case "444_10":
      return { sub: "444", depth: "10" };
    case "444_8":
      return { sub: "444", depth: "8" };
    case "420_10":
      return { sub: "420", depth: "10" };
    case "420_8":
      return { sub: "420", depth: "8" };
    default:
      return { depth: "auto" };
  }
}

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
  if (dev.is_self) return "本机就绪";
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
    return `局域网${rttTxt}`;
  }
  if (kind === "tailscale") {
    if (lm === "relay") return `Tailscale 中继${rttTxt}`;
    return `Tailscale${rttTxt}`;
  }
  if (kind === "p2p_relay" || lm === "relay") {
    return `加密中继${rttTxt}`;
  }
  if (kind === "p2p_direct") {
    if (lm === "lan") return `局域网${rttTxt}`;
    return `P2P 直连${rttTxt}`;
  }
  return linkLabel(dev);
}

function isShortHostIp(s: string): boolean {
  const t = s.trim();
  return t.length > 0 && t.length <= 24 && (t.includes(".") || t.includes(":"));
}

function formatDeviceAddress(dev: PeerDevice): string {
  if (isShortHostIp(dev.ip)) return dev.ip;
  const ipv4Route = (dev.routes || []).find(
    (r) =>
      r.available &&
      (r.kind === "lan_direct" || r.kind === "tailscale") &&
      isShortHostIp(r.target)
  );
  if (ipv4Route) return ipv4Route.target;
  if (dev.ip.length > 24 && !dev.ip.includes(".")) {
    return `节点 ${dev.ip.slice(0, 6)}…${dev.ip.slice(-4)}`;
  }
  return dev.ip;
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

function readCachedPreviewUrl(dev: PeerDevice): string | null {
  const candidates = [dev.id, dev.endpoint_id || "", dev.name].filter(Boolean);
  for (const key of candidates) {
    try {
      const raw = localStorage.getItem(cachePreviewKey(key));
      if (raw) {
        const parsed = JSON.parse(raw) as { url?: string };
        if (parsed?.url) return parsed.url;
      }
    } catch {
      // ignore storage errors
    }
  }
  return null;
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
  localOs = "macos",
  themeMode,
  resolvedTheme,
  onChangeTheme,
  accentColor,
  onChangeAccent,
}: ConsoleViewProps) {
  const [devices, setDevices] = useState<PeerDevice[]>([]);
  const [isWinMaximized, setIsWinMaximized] = useState(false);
  const [initialLoading, setInitialLoading] = useState(true);
  const [bootProgress, setBootProgress] = useState(14);
  const [bootPhase, setBootPhase] = useState("正在启动 P2P 引擎与加密工作区...");
  const [selectedId, setSelectedId] = useState<string>("");
  const [navSection, setNavSection] = useState<"device" | "all">("device");
  const [myDevOpen, setMyDevOpen] = useState(true);
  const [quickOpen, setQuickOpen] = useState(true);

  const [drawer, setDrawer] = useState<DrawerKind>(null);
  const [renderedDrawer, setRenderedDrawer] = useState<DrawerKind>(null);
  const [settingsTab, setSettingsTab] = useState<SettingsTab>("stream");
  const [moreModesOpen, setMoreModesOpen] = useState(false);
  const [proCodecOpen, setProCodecOpen] = useState(false);
  const [restartingService, setRestartingService] = useState(false);
  const [autostartSaving, setAutostartSaving] = useState(false);
  const [deleteTarget, setDeleteTarget] = useState<PeerDevice | null>(null);
  const [renderedDeleteTarget, setRenderedDeleteTarget] = useState<PeerDevice | null>(null);
  const [deletingDevice, setDeletingDevice] = useState(false);
  const [terminalPopover, setTerminalPopover] = useState(false);
  const [routePopoverOpen, setRoutePopoverOpen] = useState(false);
  const [probingRoutes, setProbingRoutes] = useState(false);

  const initPrefs = useRef(loadSavedStreamPrefs()).current;
  const [preset, setPreset] = useState<QualityPreset>(
    initPrefs.preset ?? "true_color_office"
  );
  const [fpsOption, setFpsOption] = useState<number>(() => {
    const allowed = [30, 60, 90, 120, 144];
    if (typeof initPrefs.fpsOption === "number" && allowed.includes(initPrefs.fpsOption)) {
      return initPrefs.fpsOption;
    }
    return initPrefs.preset === "smooth_low_bandwidth" ? 60 : 120;
  });
  const [chromaSubsampling, setChromaSubsampling] = useState<ChromaSubsampling>(() => {
    if (initPrefs.chromaSubsampling === "444" || initPrefs.chromaSubsampling === "420") {
      return initPrefs.chromaSubsampling;
    }
    return initPrefs.preset === "smooth_low_bandwidth" ? "420" : "444";
  });
  const [colorBitDepth, setColorBitDepth] = useState<ColorBitDepth>(() => {
    if (
      initPrefs.colorBitDepth === "auto" ||
      initPrefs.colorBitDepth === "10" ||
      initPrefs.colorBitDepth === "8"
    ) {
      return initPrefs.colorBitDepth;
    }
    return "auto";
  });
  const [resOption, setResOption] = useState<string>(
    initPrefs.resOption ?? "2560x1600"
  );
  const [dpiOption, setDpiOption] = useState<number>(initPrefs.dpiOption ?? 0);
  const [bitrateOption, setBitrateOption] = useState<number>(
    initPrefs.bitrateOption ?? 0
  );
  const [mouseMode, setMouseMode] = useState<MouseMode>(
    initPrefs.mouseMode ?? "free_absolute"
  );
  const [keymapMode, setKeymapMode] = useState<KeymapMode>(
    initPrefs.keymapMode ?? "office_smart"
  );
  const [displayMode, setDisplayMode] = useState<DisplayMode>(
    initPrefs.displayMode ??
      (initPrefs.virtualDisplay === false
        ? initPrefs.privacyScreen === false
          ? "physical"
          : "physical_privacy"
        : initPrefs.privacyScreen === false
        ? "virtual_extended"
        : "super_screen")
  );
  const [screenPx, setScreenPx] = useState<[number, number]>([3024, 1890]);

  useEffect(() => {
    if (displayMode === "virtual_extended") {
      setMoreModesOpen(true);
    }
  }, [displayMode]);

  useEffect(() => {
    if (drawer) {
      setRenderedDrawer(drawer);
      return;
    }
    const timer = window.setTimeout(() => {
      setRenderedDrawer(null);
    }, 210);
    return () => window.clearTimeout(timer);
  }, [drawer]);

  useEffect(() => {
    if (deleteTarget) {
      setRenderedDeleteTarget(deleteTarget);
      return;
    }
    const timer = window.setTimeout(() => {
      setRenderedDeleteTarget(null);
    }, 150);
    return () => window.clearTimeout(timer);
  }, [deleteTarget]);

  useEffect(() => {
    try {
      localStorage.setItem(
        STREAM_PREFS_KEY,
        JSON.stringify({
          preset,
          fpsOption,
          chromaSubsampling,
          colorBitDepth,
          resOption,
          dpiOption,
          bitrateOption,
          mouseMode,
          keymapMode,
          displayMode,
          virtualDisplay: usesVirtualDisplay(displayMode),
          privacyScreen: hidesPhysicalDisplays(displayMode),
        })
      );
    } catch {
      // ignore storage errors
    }
  }, [
    preset,
    fpsOption,
    chromaSubsampling,
    colorBitDepth,
    resOption,
    dpiOption,
    bitrateOption,
    mouseMode,
    keymapMode,
    displayMode,
  ]);

  function openSettings(tab: SettingsTab = "stream") {
    setTerminalPopover(false);
    setSettingsTab(tab);
    setDrawer("settings");
    refreshLocalHostStatus();
    invoke<WorkspaceConfig>("get_workspace_config")
      .then((c) => {
        if (c) {
          savedWsRef.current = c;
          setWsConfig(c);
        }
      })
      .catch(() => {});
  }

  async function handleRestartHostService() {
    if (restartingService) return;
    setRestartingService(true);
    try {
      const fresh = await invoke<LocalHostStatus>("restart_local_host_service");
      setHostStatus(fresh);
      await refreshDevices();
      showToast("本机后台服务已重启");
    } catch (e) {
      showToast(`重启后台服务失败: ${String(e)}`);
    } finally {
      setRestartingService(false);
    }
  }

  async function handleToggleAutostart(next: boolean) {
    if (autostartSaving) return;
    setAutostartSaving(true);
    try {
      const actual = await invoke<boolean>("set_autostart_enabled", {
        enabled: next,
      });
      setHostStatus((prev) =>
        prev ? { ...prev, autostart_enabled: actual } : prev
      );
      showToast(actual ? "已开启开机自动启动 FastDesk" : "已关闭开机自动启动");
    } catch (e) {
      showToast(`修改开机启动失败: ${String(e)}`);
    } finally {
      setAutostartSaving(false);
    }
  }

  async function handleRemoveKnownPeer(endpointId: string, peerName: string) {
    try {
      const displayLabel =
        wsConfig.peer_aliases?.[endpointId.toLowerCase()]?.trim() ||
        wsConfig.peer_aliases?.[peerName.toLowerCase()]?.trim() ||
        peerName;
      const updated = await invoke<WorkspaceConfig>("remove_device", {
        deviceId: endpointId,
        name: peerName,
        endpointId,
        hideAutoDiscovery: true,
      });
      savedWsRef.current = updated;
      setWsConfig(updated);
      await refreshDevices();
      showToast(`已移除设备 ${displayLabel}`);
    } catch (e) {
      showToast(`移除设备失败: ${String(e)}`);
    }
  }

  async function handleConfirmDeleteDevice(dev: PeerDevice) {
    if (deletingDevice) return;
    setDeletingDevice(true);
    try {
      const displayLabel = getDeviceDisplayName(dev);
      const extraIps = (dev.routes || [])
        .map((r) => r.target)
        .filter((t) => Boolean(t));
      const updated = await invoke<WorkspaceConfig>("remove_device", {
        deviceId: dev.id,
        name: dev.name,
        endpointId: dev.endpoint_id ?? null,
        ip: dev.ip,
        mediaPort: dev.media_port,
        extraIps,
        hideAutoDiscovery: true,
      });
      savedWsRef.current = updated;
      setWsConfig(updated);
      try {
        localStorage.removeItem(cachePreviewKey(dev.id));
        if (dev.endpoint_id && dev.endpoint_id !== dev.id) {
          localStorage.removeItem(cachePreviewKey(dev.endpoint_id));
        }
        if (dev.name !== dev.id) {
          localStorage.removeItem(cachePreviewKey(dev.name));
        }
      } catch {
        // ignore storage errors
      }
      setPreviewMap((prev) => {
        if (!(dev.id in prev)) return prev;
        const copy = { ...prev };
        delete copy[dev.id];
        return copy;
      });
      setDevices((prev) => {
        const remaining = prev.filter((item) => item.id !== dev.id);
        if (selectedId === dev.id) {
          const nextSel =
            remaining.find((d) => !d.is_self && d.online) ??
            remaining.find((d) => !d.is_self) ??
            remaining[0];
          if (nextSel) setSelectedId(nextSel.id);
        }
        return remaining;
      });
      setDeleteTarget(null);
      await refreshDevices(true);
      showToast(`已删除设备 ${displayLabel}`);
    } catch (e) {
      showToast(`删除设备失败: ${String(e)}`);
    } finally {
      setDeletingDevice(false);
    }
  }

  async function handleRestoreHiddenDevices(target?: string, label?: string) {
    try {
      const updated = await invoke<WorkspaceConfig>("restore_hidden_devices", {
        target: target ?? null,
      });
      savedWsRef.current = updated;
      setWsConfig(updated);
      await refreshDevices();
      showToast(
        label
          ? `已恢复设备「${label}」（在线或同工作区设备将重新显示）`
          : "已恢复全部已移除设备（局域网或同工作区设备将重新显示）"
      );
    } catch (e) {
      showToast(`恢复设备失败: ${String(e)}`);
    }
  }

  const [editingDeviceId, setEditingDeviceId] = useState<string | null>(null);
  const [editingSurface, setEditingSurface] = useState<
    "header" | "self-card" | "sidebar" | null
  >(null);
  const [editingNameDraft, setEditingNameDraft] = useState("");
  const [renamingSaving, setRenamingSaving] = useState(false);
  const renameInputRef = useRef<HTMLInputElement | null>(null);
  const renameEscapedRef = useRef(false);
  const renameSubmittingRef = useRef(false);
  const bgPreviewTsRef = useRef<Record<string, number>>({});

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
  const [renderedToast, setRenderedToast] = useState("");
  const [connecting, setConnecting] = useState(false);
  const [pairModal, setPairModal] = useState<{
    dev: PeerDevice;
    pin: string;
    webUrl: string;
    status: string;
  } | null>(null);
  const [renderedPairModal, setRenderedPairModal] = useState<{
    dev: PeerDevice;
    pin: string;
    webUrl: string;
    status: string;
  } | null>(null);

  useEffect(() => {
    if (pairModal) {
      setRenderedPairModal(pairModal);
      return;
    }
    const timer = window.setTimeout(() => {
      setRenderedPairModal(null);
    }, 150);
    return () => window.clearTimeout(timer);
  }, [pairModal]);

  useEffect(() => {
    if (toast) {
      setRenderedToast(toast);
      return;
    }
    const timer = window.setTimeout(() => {
      setRenderedToast("");
    }, 165);
    return () => window.clearTimeout(timer);
  }, [toast]);

  // File transfer drawer state
  const [dirListing, setDirListing] = useState<RemoteDirListing | null>(null);
  const [filesLoading, setFilesLoading] = useState(false);
  const [uploadingFile, setUploadingFile] = useState<string | null>(null);
  const [draggingFile, setDraggingFile] = useState(false);
  const [tccBannerDismissed, setTccBannerDismissed] = useState(false);
  const fileInputRef = useRef<HTMLInputElement | null>(null);
  const toastTimerRef = useRef<number | null>(null);
  const savedWsRef = useRef<WorkspaceConfig | null>(null);

  // Clipboard drawer state
  const [clipPaused, setClipPaused] = useState(false);
  const [clipItems, setClipItems] = useState<ClipHistoryItem[]>([]);
  const [clipFilter, setClipFilter] = useState<"all" | "text" | "image">("all");
  const [clipSyncing, setClipSyncing] = useState(false);
  const drawerRef = useRef<DrawerKind>(null);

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
    hidden_peers: [],
    auto_switch_better_route: false,
    auto_unlock_on_connect: true,
    peer_unlock_secrets: {},
    peer_route_prefs: {},
    peer_aliases: {},
    preferred_codec: "auto",
    chroma_profile: "auto",
    color_full_range: true,
    fec_group_size: 4,
    vfr_enabled: false,
  });
  const [unlockModalPeer, setUnlockModalPeer] = useState<PeerDevice | null>(null);
  const [unlockPwdInput, setUnlockPwdInput] = useState("");
  const [unlockSaving, setUnlockSaving] = useState(false);
  const [wsSaving, setWsSaving] = useState(false);
  const [wsQrUri, setWsQrUri] = useState("");
  const [wsQrSvg, setWsQrSvg] = useState("");
  const [wsImportText, setWsImportText] = useState("");
  const [quickJoinText, setQuickJoinText] = useState("");
  const [quickJoining, setQuickJoining] = useState(false);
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

  // Frosted connection topology & progress dock state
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
    if (toastTimerRef.current) {
      window.clearTimeout(toastTimerRef.current);
    }
    const isError = /失败|无效|错误|超过|拒绝|不可用|异常|未找到/.test(msg);
    toastTimerRef.current = window.setTimeout(() => {
      setToast((cur) => (cur === msg ? "" : cur));
    }, isError ? 5500 : 2800);
  }

  useEffect(() => {
    if (!initialLoading) return;
    const t1 = window.setTimeout(() => {
      setBootProgress((p) => (p < 42 ? 42 : p));
      setBootPhase("正在扫描附近和已配对设备...");
    }, 240);
    const t2 = window.setTimeout(() => {
      setBootProgress((p) => (p < 72 ? 72 : p));
      setBootPhase("正在探测可用直连通道与延迟...");
    }, 680);
    const t3 = window.setTimeout(() => {
      setBootProgress((p) => (p < 88 ? 88 : p));
      setBootPhase("正在整理设备列表...");
    }, 1250);
    return () => {
      window.clearTimeout(t1);
      window.clearTimeout(t2);
      window.clearTimeout(t3);
    };
  }, [initialLoading]);

  const refreshDevicesRef = useRef<(silent?: boolean, force?: boolean) => Promise<void>>(
    async () => {}
  );
  const refreshInFlightRef = useRef(false);
  const pendingForceRefreshRef = useRef(false);
  const telemetryActiveRef = useRef(false);
  const lastSessionEndRefreshTsRef = useRef(0);
  const connectingRef = useRef(false);
  const lastAutoRefreshTsRef = useRef(0);
  const previewRefreshTsRef = useRef<Record<string, number>>({});
  connectingRef.current = connecting;

  async function refreshDevices(silent = false, force = false) {
    if (refreshInFlightRef.current) {
      if (force) {
        pendingForceRefreshRef.current = true;
      }
      if (silent || force) {
        return;
      }
    }
    const seq = ++refreshSeqRef.current;
    refreshInFlightRef.current = true;
    if (!silent) {
      setRefreshingNodes(true);
    }
    try {
      const prevSelectedName = devices
        .find((d) => d.id === selectedId)
        ?.name?.toLowerCase();
      const [list, scr] = await Promise.all([
        invoke<PeerDevice[]>("discover_devices"),
        invoke<[number, number]>("get_screen_resolution").catch(() => null),
      ]);
      if (seq !== refreshSeqRef.current) return;
      if (initialLoading) {
        setBootProgress(100);
        setBootPhase(
          list.length > 0 ? `已发现 ${list.length} 台设备` : "扫描完成"
        );
        await new Promise((r) => window.setTimeout(r, 180));
        if (seq !== refreshSeqRef.current) return;
      }
      setDevices(list);
      setInitialLoading(false);
      if (scr) setScreenPx(scr);
      setPreviewMap((prev) => {
        let next: typeof prev | null = null;
        for (const d of list) {
          if (d.is_self || prev[d.id]?.url) continue;
          const cachedUrl = readCachedPreviewUrl(d);
          if (cachedUrl) {
            if (!next) next = { ...prev };
            next[d.id] = { url: cachedUrl, source: "cached" };
          }
        }
        return next ?? prev;
      });
      prefetchOnlinePreviews(list).catch(() => {});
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
        setInitialLoading(false);
        if (!silent) {
          showToast(`设备扫描失败: ${String(e)}`);
        }
      }
    } finally {
      if (seq === refreshSeqRef.current) {
        refreshInFlightRef.current = false;
        lastAutoRefreshTsRef.current = Date.now();
        if (!silent) {
          setRefreshingNodes(false);
        }
        if (pendingForceRefreshRef.current) {
          pendingForceRefreshRef.current = false;
          refreshDevicesRef.current(true, true).catch(() => {});
        }
      }
    }
  }
  refreshDevicesRef.current = refreshDevices;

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
      if (savedWsRef.current) {
        savedWsRef.current = {
          ...savedWsRef.current,
          peer_route_prefs: updated.peer_route_prefs,
        };
      }
      setWsConfig((cur) => ({
        ...cur,
        peer_route_prefs: updated.peer_route_prefs,
      }));
      await refreshDevices();
      setRoutePopoverOpen(false);
      const displayLabel = getDeviceDisplayName(dev);
      showToast(
        kind === "auto"
          ? `${displayLabel} 已恢复自动优选链路`
          : `${displayLabel} 已选择：${routeKindShortName(kind)}`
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
      if (savedWsRef.current) {
        savedWsRef.current = {
          ...savedWsRef.current,
          auto_switch_better_route: updated.auto_switch_better_route,
        };
      }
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

  useEffect(() => {
    if (!editingDeviceId || !editingSurface) return;
    const raf = window.requestAnimationFrame(() => {
      renameInputRef.current?.focus();
      renameInputRef.current?.select();
    });
    return () => window.cancelAnimationFrame(raf);
  }, [editingDeviceId, editingSurface]);

  // Clear focus on underlying buttons whenever drawers/popovers open or close to prevent stuck pressed states
  useEffect(() => {
    drawerRef.current = drawer;
    const active = document.activeElement as HTMLElement | null;
    if (active && active.tagName === "BUTTON") {
      active.blur();
    }
  }, [drawer, routePopoverOpen, terminalPopover]);

  useEffect(() => {
    if (localOs !== "windows") return;
    let alive = true;
    const win = getCurrentWindow();
    const syncMax = () => {
      win.isMaximized()
        .then((v) => {
          if (alive) setIsWinMaximized(v);
        })
        .catch(() => {});
    };
    syncMax();
    window.addEventListener("resize", syncMax);
    return () => {
      alive = false;
      window.removeEventListener("resize", syncMax);
    };
  }, [localOs]);

  useEffect(() => {
    invoke<WorkspaceConfig>("get_workspace_config")
      .then((c) => {
        if (c) {
          savedWsRef.current = c;
          setWsConfig(c);
          if (c.chroma_profile) {
            const parsed = parseChromaProfile(c.chroma_profile);
            if (parsed.sub) setChromaSubsampling(parsed.sub);
            setColorBitDepth(parsed.depth);
          }
          if (
            c.default_display_mode === "super_screen" ||
            c.default_display_mode === "virtual_extended" ||
            c.default_display_mode === "physical" ||
            c.default_display_mode === "physical_privacy"
          ) {
            setDisplayMode(c.default_display_mode);
          }
        }
      })
      .catch(() => {});
    invoke<{ paused: boolean }>("get_clipboard_history")
      .then((res) => {
        if (res && typeof res.paused === "boolean") {
          setClipPaused(res.paused);
        }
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

    let unlistenAutostart: (() => void) | null = null;
    listen<boolean>("fastdesk-autostart-changed", (ev) => {
      const enabled = Boolean(ev.payload);
      setHostStatus((prev) =>
        prev ? { ...prev, autostart_enabled: enabled } : prev
      );
    })
      .then((fn) => {
        unlistenAutostart = fn;
      })
      .catch(() => {});

    let unlistenClipUpdated: (() => void) | null = null;
    listen("fastdesk-clipboard-updated", () => {
      if (drawerRef.current === "clipboard") {
        loadClipboardDrawer();
      }
    })
      .then((fn) => {
        unlistenClipUpdated = fn;
      })
      .catch(() => {});

    const triggerSessionEndRefresh = () => {
      const now = Date.now();
      if (now - lastSessionEndRefreshTsRef.current < 1500) return;
      lastSessionEndRefreshTsRef.current = now;
      lastAutoRefreshTsRef.current = now;
      refreshDevicesRef.current(true, true).catch(() => {});
      refreshLocalHostStatus();
    };

    let unlistenSessionEnded: (() => void) | null = null;
    listen("fastdesk-session-ended", () => {
      triggerSessionEndRefresh();
    })
      .then((fn) => {
        unlistenSessionEnded = fn;
      })
      .catch(() => {});

    const bgCheckTimer = setTimeout(() => {
      checkAppUpdate(false);
    }, 2200);

    const t = setInterval(async () => {
      try {
        const res = await invoke<StreamTelemetry>("get_stream_telemetry");
        setTelemetry(res);
        const nowActive = Boolean(res?.active);
        const wasActive = telemetryActiveRef.current;
        telemetryActiveRef.current = nowActive;
        if (wasActive && !nowActive) {
          triggerSessionEndRefresh();
        }
      } catch {
        // ignore outside tauri
      }
    }, 600);

    const idlePeerRefresh = window.setInterval(() => {
      if (document.hidden || connectingRef.current || telemetryActiveRef.current) return;
      const now = Date.now();
      if (now - lastAutoRefreshTsRef.current < 6500) return;
      lastAutoRefreshTsRef.current = now;
      refreshDevicesRef.current(true).catch(() => {});
    }, 8000);

    const onFocusRefresh = () => {
      if (document.hidden || connectingRef.current || telemetryActiveRef.current) return;
      const now = Date.now();
      if (now - lastAutoRefreshTsRef.current < 3000) return;
      lastAutoRefreshTsRef.current = now;
      refreshDevicesRef.current(true).catch(() => {});
    };
    const onVisibilityRefresh = () => {
      if (!document.hidden) {
        onFocusRefresh();
      }
    };
    const onOnlineRefresh = () => {
      if (connectingRef.current) return;
      lastAutoRefreshTsRef.current = Date.now();
      refreshDevicesRef.current(true, true).catch(() => {});
      refreshLocalHostStatus();
    };
    window.addEventListener("focus", onFocusRefresh);
    document.addEventListener("visibilitychange", onVisibilityRefresh);
    window.addEventListener("online", onOnlineRefresh);

    return () => {
      clearInterval(t);
      window.clearInterval(idlePeerRefresh);
      window.removeEventListener("focus", onFocusRefresh);
      document.removeEventListener("visibilitychange", onVisibilityRefresh);
      window.removeEventListener("online", onOnlineRefresh);
      clearTimeout(bgCheckTimer);
      if (probeHideTimer.current) window.clearTimeout(probeHideTimer.current);
      if (latencyBadgeTimer.current) window.clearTimeout(latencyBadgeTimer.current);
      if (toastTimerRef.current) window.clearTimeout(toastTimerRef.current);
      if (unlistenUpdate) unlistenUpdate();
      if (unlistenConnect) unlistenConnect();
      if (unlistenAutoSwitch) unlistenAutoSwitch();
      if (unlistenAutostart) unlistenAutostart();
      if (unlistenClipUpdated) unlistenClipUpdated();
      if (unlistenSessionEnded) unlistenSessionEnded();
    };
  }, []);

  useEffect(() => {
    invoke<PassphraseStrength>("assess_passphrase", {
      passphrase: wsConfig.passphrase,
    })
      .then(setKeyStrength)
      .catch(() => {});
  }, [wsConfig.passphrase]);

  useEffect(() => {
    if (!wsConfig.host_mode_enabled) return;
    if (hostStatus?.sidecar_ready && hostStatus?.media_ready) return;
    let attempts = 0;
    const timer = window.setInterval(() => {
      attempts += 1;
      refreshLocalHostStatus();
      if (attempts >= 10) {
        window.clearInterval(timer);
      }
    }, 1000);
    return () => window.clearInterval(timer);
  }, [wsConfig.host_mode_enabled, hostStatus?.sidecar_ready, hostStatus?.media_ready]);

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

  async function quickImportPairCode(rawInput: string) {
    const trimmed = rawInput.trim();
    if (!trimmed || quickJoining) return;
    setQuickJoining(true);
    try {
      const isRelayOnly =
        trimmed.includes("fastdesk://relay") ||
        (trimmed.startsWith("{") &&
          trimmed.includes("\"relay_url\"") &&
          !trimmed.includes("\"passphrase\""));
      if (isRelayOnly) {
        const updated = await invoke<WorkspaceConfig>("import_relay_uri", {
          uri: trimmed,
        });
        savedWsRef.current = updated;
        setWsConfig(updated);
        setQuickJoinText("");
        setWsImportText("");
        setRelayImportText("");
        if (updated.passphrase) await renderWorkspaceQr();
        await refreshDevices();
        showToast("已接入私有中继加速节点");
        return;
      }
      const imported = await invoke<WorkspaceConfig>("import_workspace_qr", {
        uri: trimmed,
      });
      savedWsRef.current = imported;
      setWsConfig(imported);
      setQuickJoinText("");
      setWsImportText("");
      if (drawer === "workspace") setDrawer(null);
      await renderWorkspaceQr();
      const updated = await invoke<PeerDevice[]>("discover_devices");
      if (updated && updated.length > 0) {
        setDevices(updated);
        const remote = updated.find((d) => !d.is_self);
        if (remote) setSelectedId(remote.id);
      } else {
        await refreshDevices();
      }
      showToast("配对成功，已添加设备到左侧列表");
    } catch (e) {
      showToast(`连接码或中继码无效：${String(e)}`);
    } finally {
      setQuickJoining(false);
    }
  }

  async function saveWorkspace(nextCfg: WorkspaceConfig) {
    setWsSaving(true);
    try {
      const saved = await invoke<WorkspaceConfig>("save_workspace_config", {
        config: nextCfg,
      });
      savedWsRef.current = saved;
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

  // Auto-save switch toggles against the last committed config so unsaved text edits
  // (device_name / passphrase / relay_url / rendezvous_url / invite_code) are never clobbered
  // or accidentally committed mid-edit.
  async function patchWorkspaceToggle(
    patch: Partial<WorkspaceConfig>,
    silentToast = false
  ) {
    const base = savedWsRef.current ?? wsConfig;
    const nextToSave: WorkspaceConfig = {
      ...base,
      accent_color: accentColor,
      ...patch,
    };
    setWsSaving(true);
    try {
      const saved = await invoke<WorkspaceConfig>("save_workspace_config", {
        config: nextToSave,
      });
      savedWsRef.current = saved;
      setWsConfig((cur) => ({
        ...saved,
        device_name: "device_name" in patch ? saved.device_name : cur.device_name,
        passphrase: "passphrase" in patch ? saved.passphrase : cur.passphrase,
        relay_url: "relay_url" in patch ? saved.relay_url : cur.relay_url,
        rendezvous_url:
          "rendezvous_url" in patch ? saved.rendezvous_url : cur.rendezvous_url,
        invite_code: "invite_code" in patch ? saved.invite_code : cur.invite_code,
        peer_aliases:
          "peer_aliases" in patch
            ? saved.peer_aliases
            : cur.peer_aliases ?? saved.peer_aliases,
      }));
      await renderWorkspaceQr();
      await refreshLocalHostStatus();
      await refreshDevices();
      if (!silentToast) {
        showToast("设置已保存");
      }
    } catch (e) {
      showToast(`保存设置失败: ${String(e)}`);
    } finally {
      setWsSaving(false);
    }
  }

  const currentDevice =
    devices.find((d) => d.id === selectedId) ?? devices[0] ?? null;

  function getPeerAliasKey(dev: PeerDevice): string {
    return (dev.endpoint_id || dev.id || dev.name).trim().toLowerCase();
  }

  function getDeviceDisplayName(dev: PeerDevice): string {
    if (dev.is_self) {
      return wsConfig.device_name.trim() || dev.name;
    }
    const aliases = wsConfig.peer_aliases || {};
    const candidates = [dev.endpoint_id || "", dev.id, dev.name];
    for (const raw of candidates) {
      const k = raw.trim().toLowerCase();
      if (k && aliases[k]?.trim()) {
        return aliases[k].trim();
      }
    }
    return dev.name;
  }

  function startInlineRename(
    dev: PeerDevice,
    surface: "header" | "self-card" | "sidebar"
  ) {
    if (renamingSaving) return;
    renameEscapedRef.current = false;
    setEditingDeviceId(dev.id);
    setEditingSurface(surface);
    setEditingNameDraft(getDeviceDisplayName(dev));
  }

  function cancelInlineRename() {
    renameEscapedRef.current = true;
    setEditingDeviceId(null);
    setEditingSurface(null);
  }

  async function commitInlineRename(dev: PeerDevice) {
    if (renameEscapedRef.current || renameSubmittingRef.current) {
      renameEscapedRef.current = false;
      return;
    }
    const currentShown = getDeviceDisplayName(dev);
    const nextTrimmed = editingNameDraft.trim().slice(0, 48);
    setEditingDeviceId(null);
    setEditingSurface(null);

    if (dev.is_self) {
      if (!nextTrimmed || nextTrimmed === currentShown) return;
    } else if (nextTrimmed === currentShown) {
      return;
    }

    const aliasToSave =
      !dev.is_self && (!nextTrimmed || nextTrimmed === dev.name)
        ? ""
        : nextTrimmed;

    renameSubmittingRef.current = true;
    setRenamingSaving(true);
    try {
      const fallbackKeys = Array.from(
        new Set(
          [dev.endpoint_id || "", dev.id, dev.name]
            .map((s) => s.trim().toLowerCase())
            .filter(Boolean)
        )
      );
      const updated = await invoke<WorkspaceConfig>("set_peer_alias", {
        peerKey: getPeerAliasKey(dev),
        alias: aliasToSave,
        isSelf: dev.is_self,
        fallbackKeys,
      });
      if (savedWsRef.current) {
        savedWsRef.current = {
          ...savedWsRef.current,
          device_name: updated.device_name,
          peer_aliases: updated.peer_aliases,
        };
      }
      setWsConfig((cur) => ({
        ...cur,
        device_name: updated.device_name,
        peer_aliases: updated.peer_aliases,
      }));
      if (dev.is_self) {
        setDevices((prev) =>
          prev.map((d) =>
            d.is_self ? { ...d, name: updated.device_name } : d
          )
        );
      }
      showToast(
        aliasToSave
          ? `已重命名为「${aliasToSave}」`
          : `已恢复默认设备名「${dev.name}」`
      );
    } catch (e) {
      showToast(`修改名称失败: ${String(e)}`);
    } finally {
      renameSubmittingRef.current = false;
      setRenamingSaving(false);
    }
  }

  async function prefetchOnlinePreviews(list: PeerDevice[]) {
    const now = Date.now();
    const candidates = list
      .filter((d) => !d.is_self && d.online && d.host_ready)
      .filter((d) => {
        const prevTs = bgPreviewTsRef.current[d.id] ?? 0;
        return now - prevTs > 180000;
      })
      .slice(0, 3);
    if (candidates.length === 0) return;

    await Promise.allSettled(
      candidates.map(async (dev) => {
        bgPreviewTsRef.current[dev.id] = Date.now();
        try {
          const res = await invoke<PreviewResponse>("fetch_host_preview", {
            ip: dev.ip,
            sidecarPort: dev.sidecar_port,
            refresh: false,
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
          // ignore background preview fetch failure
        }
      })
    );
  }

  async function loadDevicePreview(dev: PeerDevice, forceRefresh: boolean) {
    if (!dev || dev.is_self) return;
    // Populate cached thumbnail immediately if not in memory yet
    if (!previewMap[dev.id]) {
      const cachedUrl = readCachedPreviewUrl(dev);
      if (cachedUrl) {
        setPreviewMap((m) => ({
          ...m,
          [dev.id]: { url: cachedUrl, source: "cached" },
        }));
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
        // If preview fetched live from a peer whose cached card still shows host_ready=false
        // (e.g. peer booted after our initial scan), silently re-probe so the CTA updates.
        if (!dev.host_ready) {
          const now = Date.now();
          const prevTs = previewRefreshTsRef.current[dev.id] ?? 0;
          if (now - prevTs > 12000) {
            previewRefreshTsRef.current[dev.id] = now;
            refreshDevicesRef.current(true).catch(() => {});
          }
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
      showToast(`${getDeviceDisplayName(dev)} 当前离线`);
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
    const usePreset: QualityPreset =
      chromaSubsampling === "444"
        ? "true_color_office"
        : fpsOption >= 120
        ? "low_latency_gaming"
        : "smooth_low_bandwidth";
    const useFps = fpsOption;
    const useBitrate = bitrateOption;
    const useChromaProfile = composeChromaProfile(chromaSubsampling, colorBitDepth);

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
      virtual_display: usesVirtualDisplay(displayMode),
      privacy_screen: hidesPhysicalDisplays(displayMode),
      display_mode: displayMode,
      dpi_percent: dpiOption > 0 ? dpiOption : null,
      preferred_route: dev.preferred_route ?? "auto",
      preferred_codec: wsConfig.preferred_codec ?? "auto",
      chroma_profile: useChromaProfile,
      color_full_range: wsConfig.color_full_range ?? true,
      fec_group_size: wsConfig.fec_group_size ?? 4,
      vfr_enabled: Boolean(wsConfig.vfr_enabled),
    };

    try {
      const mode = await invoke<string>("open_stream_window", { config: cfg });
      if (mode === "live_stream" || mode === "live_stream_core") {
        if (!dev.host_ready) {
          setDevices((prev) =>
            prev.map((d) => (d.id === dev.id ? { ...d, host_ready: true } : d))
          );
          refreshDevicesRef.current(true).catch(() => {});
        }
        if (mode === "live_stream" && dpiOption > 0 && dev.os === "windows") {
          invoke("set_host_display_scale", {
            ip: dev.ip,
            sidecarPort: dev.sidecar_port,
            percent: dpiOption,
          }).catch(() => {});
        }
        const modeLabel = dev.link_mode === "relay" ? "加密中继" : "直连";
        const engTag = mode === "live_stream_core" ? "Core" : "Apollo";
        showToast(
          `已连接 ${getDeviceDisplayName(dev)} · ${engTag} · ${useFps}Hz (${modeLabel})`
        );
      }
    } catch (e) {
      const err = String(e);
      if (err.includes("NOT_PAIRED")) {
        setProbeVisible(false);
        try {
          const myPairSeq = ++pairSeqRef.current;
          const pin = await invoke<string>("generate_pair_pin");
          if (myPairSeq !== pairSeqRef.current) return;
          const webUrl =
            isShortHostIp(dev.ip) && dev.media_port !== 37989
              ? `https://${dev.ip}:${dev.media_port + 1}/pin`
              : "";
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
        if (/离线|超时|unreachable|timeout|拒绝连接|Connection refused|未找到|不可达/i.test(err)) {
          refreshDevicesRef.current(true).catch(() => {});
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
    try {
      for (const file of Array.from(fileList)) {
        if (file.size > 100 * 1024 * 1024) {
          showToast(`${file.name} 超过 100MB 浏览器缓冲限制`);
          continue;
        }
        setUploadingFile(file.name);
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
    } finally {
      setUploadingFile(null);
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

  async function copyClipItem(sha256: string) {
    try {
      await invoke("copy_clipboard_history_item", { sha256 });
      showToast("已复制到本机剪贴板");
    } catch (e) {
      showToast(`复制失败: ${String(e)}`);
    }
  }

  async function clearClipHistory() {
    try {
      await invoke("clear_clipboard_history");
      setClipItems([]);
      showToast("已清空本次会话同步记录");
    } catch (e) {
      showToast(`清空失败: ${String(e)}`);
    }
  }

  async function syncClipboardNow() {
    const targetDev =
      currentDevice && !currentDevice.is_self
        ? currentDevice
        : devices.find((d) => !d.is_self && d.online);
    if (!targetDev) {
      showToast("请先选择一台在线远端设备");
      return;
    }
    if (clipSyncing) return;
    setClipSyncing(true);
    try {
      await invoke("sync_local_clipboard_now", {
        ip: targetDev.ip,
        sidecarPort: targetDev.sidecar_port,
      });
      await loadClipboardDrawer();
      showToast(`已将本机剪贴板同步到 ${targetDev.name}`);
    } catch (e) {
      showToast(String(e));
    } finally {
      setClipSyncing(false);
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
      showToast(`已在 Terminal 打开 ${getDeviceDisplayName(currentDevice)}`);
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
  const proCodec = wsConfig.preferred_codec || "auto";
  const proFullRange = wsConfig.color_full_range ?? true;
  const proFec = wsConfig.fec_group_size ?? 4;
  const proVfr = Boolean(wsConfig.vfr_enabled);
  const hasCustomProCodec =
    proCodec !== "auto" ||
    proFullRange !== true ||
    proFec !== 4 ||
    proVfr !== false;

  const activeComboId =
    chromaSubsampling === "444" &&
    fpsOption === 120 &&
    colorBitDepth === "auto" &&
    bitrateOption === 0
      ? "office"
      : chromaSubsampling === "420" &&
        fpsOption === 60 &&
        colorBitDepth === "auto" &&
        (bitrateOption === 0 || bitrateOption === 25000)
      ? "smooth"
      : chromaSubsampling === "420" && fpsOption === 144 && bitrateOption === 80000
      ? "esports"
      : chromaSubsampling === "420" &&
        fpsOption === 60 &&
        colorBitDepth === "10" &&
        bitrateOption === 60000
      ? "cinema"
      : "custom";

  function applyColorPreferences(nextSub: ChromaSubsampling, nextDepth: ColorBitDepth) {
    setChromaSubsampling(nextSub);
    setColorBitDepth(nextDepth);
    setPreset(nextSub === "444" ? "true_color_office" : "smooth_low_bandwidth");
    const nextProfile = composeChromaProfile(nextSub, nextDepth);
    if ((wsConfig.chroma_profile || "auto") !== nextProfile) {
      patchWorkspaceToggle({ chroma_profile: nextProfile }, true);
    }
  }

  function applyComboPreset(id: "office" | "smooth" | "esports" | "cinema") {
    if (id === "office") {
      setFpsOption(120);
      setBitrateOption(0);
      applyColorPreferences("444", "auto");
    } else if (id === "smooth") {
      setFpsOption(60);
      setBitrateOption(0);
      applyColorPreferences("420", "auto");
    } else if (id === "esports") {
      setFpsOption(144);
      setBitrateOption(80000);
      applyColorPreferences("420", "8");
    } else {
      setFpsOption(60);
      setBitrateOption(60000);
      applyColorPreferences("420", "10");
    }
  }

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
        <div className="fd-sidebar-brand" data-tauri-drag-region>
          <FastDeskLogo size={20} />
          <span className="fd-brand-name">FastDesk</span>
        </div>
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
                  {initialLoading ? (
                    <div className="fd-nav-skeleton-list" aria-busy="true">
                      <div className="fd-nav-skeleton">
                        <span className="fd-skel-dot" />
                        <span className="fd-skel-bar" style={{ width: "58%" }} />
                        <span className="fd-skel-pill" />
                      </div>
                      <div className="fd-nav-skeleton">
                        <span className="fd-skel-dot" />
                        <span className="fd-skel-bar" style={{ width: "44%" }} />
                        <span className="fd-skel-pill" />
                      </div>
                    </div>
                  ) : (
                    sortedDevices.map((dev, idx) => (
                    <button
                      key={dev.id}
                      style={{ ["--enter-delay" as string]: `${Math.min(idx, 6) * 42}ms` }}
                      className={`fd-nav-row fd-row-enter ${
                        navSection === "device" && selectedId === dev.id
                          ? "active"
                          : ""
                      } ${!dev.is_self && !dev.online ? "offline" : ""}`}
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
                      {editingDeviceId === dev.id && editingSurface === "sidebar" ? (
                        <input
                          ref={renameInputRef}
                          className="fd-nav-rename-input"
                          value={editingNameDraft}
                          maxLength={48}
                          onClick={(e) => e.stopPropagation()}
                          onMouseDown={(e) => e.stopPropagation()}
                          onChange={(e) => setEditingNameDraft(e.target.value)}
                          onKeyDown={(e) => {
                            if (e.key === "Enter") {
                              e.preventDefault();
                              void commitInlineRename(dev);
                            } else if (e.key === "Escape") {
                              e.preventDefault();
                              cancelInlineRename();
                            }
                          }}
                          onBlur={() => void commitInlineRename(dev)}
                        />
                      ) : (
                        <span
                          className="fd-device-label"
                          title={`${getDeviceDisplayName(dev)}（双击可重命名）`}
                          onDoubleClick={(e) => {
                            e.stopPropagation();
                            startInlineRename(dev, "sidebar");
                          }}
                        >
                          {getDeviceDisplayName(dev)}
                        </span>
                      )}
                      <span
                        className={`fd-rtt-chip ${
                          dev.is_self
                            ? "self"
                            : !dev.online
                            ? "offline"
                            : dev.link_mode === "relay"
                            ? "relay"
                            : ""
                        }`}
                      >
                        {linkLabel(dev)}
                      </span>
                    </button>
                    ))
                  )}

                  <button
                    className={`fd-nav-row ${
                      navSection === "all" ? "active" : ""
                    }`}
                    onClick={() => setNavSection("all")}
                  >
                    <span className="fd-icon-slot">
                      <Grid size={14} />
                    </span>
                    <span className="fd-device-label">设备管理</span>
                    <span className="fd-rtt-chip">
                      {initialLoading ? "···" : devices.length}
                    </span>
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
                    <span className="fd-device-label">添加设备</span>
                  </button>
                </div>
              </div>
            </div>
          </div>
        </div>
      </aside>

      {/* Right Main Pane */}
      <main className="fd-main">
        <header
          className="fd-header"
          data-tauri-drag-region
          onDoubleClick={(e) => {
            if (localOs !== "windows") return;
            const target = e.target as HTMLElement;
            if (target.closest("button, input, a, select, textarea, .fd-header-actions")) {
              return;
            }
            getCurrentWindow().toggleMaximize().catch(() => {});
          }}
        >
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
                    ? "本机"
                    : currentDevice.online
                    ? "在线"
                    : "离线"}
                </span>
                {editingDeviceId === currentDevice.id && editingSurface === "header" ? (
                  <input
                    ref={renameInputRef}
                    className="fd-header-title-input"
                    value={editingNameDraft}
                    maxLength={48}
                    onMouseDown={(e) => e.stopPropagation()}
                    onChange={(e) => setEditingNameDraft(e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter") {
                        e.preventDefault();
                        void commitInlineRename(currentDevice);
                      } else if (e.key === "Escape") {
                        e.preventDefault();
                        cancelInlineRename();
                      }
                    }}
                    onBlur={() => void commitInlineRename(currentDevice)}
                  />
                ) : (
                  <button
                    type="button"
                    className="fd-header-title-btn"
                    title="点击修改设备名称"
                    onMouseDown={(e) => e.stopPropagation()}
                    onClick={() => startInlineRename(currentDevice, "header")}
                  >
                    <span className="fd-header-title">
                      {getDeviceDisplayName(currentDevice)}
                    </span>
                    <Pencil
                      size={12}
                      strokeWidth={1.8}
                      className="fd-header-title-edit-icon"
                    />
                  </button>
                )}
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
            ) : initialLoading ? (
              <span className="fd-header-booting">
                <span className="fd-boot-pulse-dot" />
                <span className="fd-header-title">正在发现设备</span>
              </span>
            ) : (
              <>
                <span className="fd-header-title">设备管理</span>
                <span className="fd-rtt-chip">{sortedDevices.length} 台</span>
              </>
            )}
          </div>

          {/* FastDesk Header: Delete (remote) / Workspace / Theme / Refresh / Update / Settings */}
          <div className="fd-header-actions">
            {navSection === "device" && currentDevice && !currentDevice.is_self && (
              <button
                className="fd-circle-btn danger"
                title={`删除设备「${getDeviceDisplayName(currentDevice)}」`}
                onClick={() => setDeleteTarget(currentDevice)}
              >
                <Trash2 size={14} strokeWidth={1.7} />
              </button>
            )}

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
                  : appVer?.version
                  ? `检查软件更新（当前 v${appVer.version}）`
                  : "检查软件更新"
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
              title="应用与串流设置"
              onClick={() =>
                drawer === "settings" ? setDrawer(null) : openSettings("stream")
              }
            >
              <SlidersHorizontal size={14.5} strokeWidth={1.7} />
            </button>

            {localOs === "windows" && (
              <>
                <span className="fd-win-ctrl-sep" aria-hidden="true" />
                <div className="fd-win-ctrls">
                  <button
                    type="button"
                    className="fd-win-ctrl-btn"
                    title="最小化"
                    onClick={() => getCurrentWindow().minimize().catch(() => {})}
                  >
                    <Minus size={13} strokeWidth={1.75} />
                  </button>
                  <button
                    type="button"
                    className="fd-win-ctrl-btn"
                    title={isWinMaximized ? "还原" : "最大化"}
                    onClick={() =>
                      getCurrentWindow()
                        .toggleMaximize()
                        .then(() =>
                          getCurrentWindow().isMaximized().then(setIsWinMaximized)
                        )
                        .catch(() => {})
                    }
                  >
                    {isWinMaximized ? (
                      <svg
                        width="11"
                        height="11"
                        viewBox="0 0 11 11"
                        fill="none"
                        stroke="currentColor"
                        strokeWidth="1.2"
                      >
                        <rect x="1.6" y="3.1" width="6.2" height="6.2" rx="1" />
                        <path d="M3.4 3.1V2.2a1 1 0 0 1 1-1h4.4a1 1 0 0 1 1 1v4.4a1 1 0 0 1-1 1h-0.9" />
                      </svg>
                    ) : (
                      <svg
                        width="10.5"
                        height="10.5"
                        viewBox="0 0 11 11"
                        fill="none"
                        stroke="currentColor"
                        strokeWidth="1.2"
                      >
                        <rect x="1.4" y="1.4" width="8.2" height="8.2" rx="1.2" />
                      </svg>
                    )}
                  </button>
                  <button
                    type="button"
                    className="fd-win-ctrl-btn close"
                    title="最小化到托盘"
                    onClick={() => getCurrentWindow().close().catch(() => {})}
                  >
                    <X size={13.5} strokeWidth={1.75} />
                  </button>
                </div>
              </>
            )}
          </div>
        </header>

        <div className="fd-content">
          {initialLoading ? (
            <div className="fd-stage fd-boot-stage">
              <div className="fd-boot-card">
                <div className="fd-boot-head">
                  <div className="fd-boot-radar" aria-hidden="true">
                    <span className="fd-boot-ring r1" />
                    <span className="fd-boot-ring r2" />
                    <span className="fd-boot-core" />
                  </div>
                  <div className="fd-boot-copy">
                    <strong>正在发现工作区设备</strong>
                    <span>{bootPhase}</span>
                  </div>
                  <span className="fd-boot-pct fd-mono">{bootProgress}%</span>
                </div>
                <div className="fd-boot-track" role="progressbar" aria-valuenow={bootProgress} aria-valuemin={0} aria-valuemax={100}>
                  <div
                    className="fd-boot-fill"
                    style={{ width: `${bootProgress}%` }}
                  />
                </div>
                <div className="fd-boot-skeleton-grid">
                  <div className="fd-boot-skel-tile" />
                  <div className="fd-boot-skel-tile" />
                  <div className="fd-boot-skel-tile" />
                </div>
              </div>
            </div>
          ) : navSection === "device" && currentDevice ? (
            <div className="fd-stage" key={currentDevice.id}>
              {currentDevice.is_self ? (
                <>
                  {/* Non-clickable Local Self Hero Card */}
                  <section className="fd-hero-card">
                    <div className="fd-self-hero">
                      <div className="fd-self-toprow">
                        <div className="fd-self-id-group">
                          {editingDeviceId === currentDevice.id &&
                          editingSurface === "self-card" ? (
                            <input
                              ref={renameInputRef}
                              className="fd-header-title-input"
                              value={editingNameDraft}
                              maxLength={48}
                              onChange={(e) => setEditingNameDraft(e.target.value)}
                              onKeyDown={(e) => {
                                if (e.key === "Enter") {
                                  e.preventDefault();
                                  void commitInlineRename(currentDevice);
                                } else if (e.key === "Escape") {
                                  e.preventDefault();
                                  cancelInlineRename();
                                }
                              }}
                              onBlur={() => void commitInlineRename(currentDevice)}
                            />
                          ) : (
                            <button
                              type="button"
                              className="fd-self-title-btn"
                              title="点击修改本机名称"
                              onClick={() => startInlineRename(currentDevice, "self-card")}
                            >
                              <span>{getDeviceDisplayName(currentDevice)}</span>
                              <Pencil
                                size={12.5}
                                strokeWidth={1.8}
                                className="fd-header-title-edit-icon"
                              />
                            </button>
                          )}
                          <span className="fd-self-ip">
                            {currentDevice.os === "macos"
                              ? "macOS"
                              : currentDevice.os === "windows"
                              ? "Windows"
                              : "桌面端"}
                          </span>
                        </div>
                        <div className="fd-self-toggles">
                          <div
                            className="fd-self-host-toggle"
                            title="登录后自动在后台启动 FastDesk"
                          >
                            <span>开机自启</span>
                            <button
                              className={`fd-switch ${
                                hostStatus?.autostart_enabled ? "on" : ""
                              }`}
                              disabled={autostartSaving}
                              onClick={() =>
                                handleToggleAutostart(!hostStatus?.autostart_enabled)
                              }
                            />
                          </div>
                          <span className="fd-self-toggle-sep" aria-hidden="true" />
                          <div className="fd-self-host-toggle">
                            <span>允许连入</span>
                            <button
                              className={`fd-switch ${
                                wsConfig.host_mode_enabled ? "on" : ""
                              }`}
                              onClick={() =>
                                patchWorkspaceToggle({
                                  host_mode_enabled: !wsConfig.host_mode_enabled,
                                })
                              }
                            />
                          </div>
                        </div>
                      </div>

                      <div className="fd-self-copy">
                        <span style={{ fontSize: 12.5, color: "var(--text-2)" }}>
                          {devices.some((d) => !d.is_self)
                            ? "从左侧选择设备即可远控，或复制连接码配对新设备。"
                            : "在另一台设备粘贴连接码或扫码即可建立加密直连。"}
                        </span>
                      </div>

                      <div className="fd-chip-row">
                        <span
                          className={`fd-status-chip ${
                            hostStatus?.sidecar_ready ? "ok" : ""
                          }`}
                          title="本机后台守护服务"
                        >
                          {hostStatus?.sidecar_ready ? "后台服务就绪" : "服务启动中"}
                        </span>
                        <span
                          className={`fd-status-chip ${
                            hostStatus?.media_ready ? "ok" : ""
                          }`}
                          title="本机画面编码引擎"
                        >
                          {hostStatus?.media_ready ? "可被远控" : "引擎启动中"}
                        </span>
                        <span
                          className="fd-status-chip ok"
                          style={{ cursor: "pointer" }}
                          title="查看网络与中继设置"
                          onClick={() => openSettings("network")}
                        >
                          {wsConfig.direct_only
                            ? "仅直连"
                            : wsConfig.relay_url.trim()
                            ? "P2P + 私有中继"
                            : "P2P 加密直连"}
                        </span>
                      </div>

                      {hostStatus?.os === "macos" &&
                        (hostStatus.screen_recording_granted === false ||
                          hostStatus.accessibility_granted === false) && (
                          <div className="fd-perm-guide">
                            <div className="fd-perm-guide-head">
                              <span>如需被其他电脑远程控制本机 Mac，还差系统授权：</span>
                              <button
                                className="fd-btn-sm"
                                onClick={() => refreshLocalHostStatus()}
                                title="重新检测授权状态"
                              >
                                <RefreshCw size={11.5} />
                                <span>检测</span>
                              </button>
                            </div>
                            <div className="fd-perm-steps">
                              <div className="fd-perm-step">
                                <span
                                  className={`fd-perm-dot ${
                                    hostStatus.screen_recording_granted ? "ok" : ""
                                  }`}
                                />
                                <span className="fd-perm-label">
                                  屏幕录制（传输画面）
                                </span>
                                {hostStatus.screen_recording_granted ? (
                                  <span className="fd-perm-ok">已开启</span>
                                ) : (
                                  <button
                                    className="fd-btn-sm"
                                    onClick={() =>
                                      invoke("open_system_permission", {
                                        kind: "screen",
                                      }).catch(() => {})
                                    }
                                  >
                                    前往开启
                                  </button>
                                )}
                              </div>
                              <div className="fd-perm-step">
                                <span
                                  className={`fd-perm-dot ${
                                    hostStatus.accessibility_granted ? "ok" : ""
                                  }`}
                                />
                                <span className="fd-perm-label">
                                  辅助功能（远程键鼠控制）
                                </span>
                                {hostStatus.accessibility_granted ? (
                                  <span className="fd-perm-ok">已开启</span>
                                ) : (
                                  <button
                                    className="fd-btn-sm"
                                    onClick={() =>
                                      invoke("open_system_permission", {
                                        kind: "accessibility",
                                      }).catch(() => {})
                                    }
                                  >
                                    前往开启
                                  </button>
                                )}
                              </div>
                            </div>
                            <div className="fd-perm-footer">
                              <span style={{ fontSize: 11, color: "var(--text-3)", lineHeight: 1.45, flex: 1, minWidth: 180 }}>
                                勾选 FastDesk 后点右侧重启即可生效；若开关已是蓝色仍未识别，请先点左下角「−」移除后重新添加
                              </span>
                              <button
                                className="fd-btn-primary"
                                style={{ height: 27, padding: "0 11px", fontSize: 11.5, flexShrink: 0 }}
                                onClick={() =>
                                  invoke("relaunch_app").catch((e) =>
                                    showToast(`重启失败: ${String(e)}`)
                                  )
                                }
                              >
                                <RefreshCw size={11.5} />
                                <span>授权后点此重启生效</span>
                              </button>
                            </div>
                          </div>
                        )}

                      <div className="fd-self-actions">
                        <button
                          className="fd-btn-primary"
                          onClick={() => copyPairLinkFromSelf()}
                        >
                          <Copy size={13.5} />
                          <span>复制本机连接码</span>
                        </button>
                        <button
                          className="fd-btn-sm"
                          onClick={() => {
                            setDrawer("workspace");
                            refreshLocalHostStatus();
                            if (wsConfig.passphrase) renderWorkspaceQr();
                          }}
                        >
                          <QrCode size={14} />
                          <span>扫码配对新设备</span>
                        </button>
                      </div>

                      <div className="fd-quick-join-row">
                        <input
                          className="fd-input"
                          value={quickJoinText}
                          onChange={(e) => setQuickJoinText(e.target.value)}
                          onKeyDown={(e) => {
                            if (e.key === "Enter" && quickJoinText.trim()) {
                              quickImportPairCode(quickJoinText);
                            }
                          }}
                          placeholder="粘贴设备连接码或中继加速码（支持整段聊天文字）..."
                        />
                        <button
                          className="fd-btn-sm"
                          disabled={quickJoining || !quickJoinText.trim()}
                          onClick={() => quickImportPairCode(quickJoinText)}
                        >
                          {quickJoining ? "导入中..." : "添加"}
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
                        onClick={() => openSettings("stream")}
                      >
                        <SlidersHorizontal size={14.5} strokeWidth={1.7} />
                        <span>应用设置</span>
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

                  {/* Compact Local Quick Cards (no duplicate permission blocks) */}
                  <section>
                    <div className="fd-section-head">
                      <div className="fd-section-title">本机与网络</div>
                      <span style={{ fontSize: 12, color: "var(--text-3)" }}>
                        {hostStatus?.media_ready ? "引擎就绪" : "引擎准备中"}
                      </span>
                    </div>
                    <div className="fd-quick-grid cols-2">
                      <button
                        className="fd-quick-item"
                        onClick={() => openSettings("network")}
                      >
                        <strong style={{ fontSize: 13 }}>中继与网络</strong>
                        <span className="fd-quick-sub">
                          {wsConfig.direct_only
                            ? "仅点对点直连"
                            : wsConfig.relay_url.trim()
                            ? "已接入私有中继"
                            : "默认 P2P 直连 · 可配置私有中继"}
                        </span>
                      </button>

                      <button
                        className="fd-quick-item"
                        onClick={async () => {
                          await Promise.all([
                            refreshDevices(),
                            refreshLocalHostStatus(),
                          ]);
                          showToast("已刷新设备与网络状态");
                        }}
                      >
                        <strong style={{ fontSize: 13 }}>刷新设备</strong>
                        <span className="fd-quick-sub">
                          {wsConfig.enable_lan_mdns
                            ? "局域网发现已开 · 点击重新扫描"
                            : "手动配对 · 点击重新探测"}
                        </span>
                      </button>
                    </div>
                  </section>
                </>
              ) : (
                <>
                  {/* Compact macOS TCC permission reminder when local host mode is enabled */}
                  {hostStatus?.os === "macos" &&
                    wsConfig.host_mode_enabled &&
                    !tccBannerDismissed &&
                    (hostStatus.screen_recording_granted === false ||
                      hostStatus.accessibility_granted === false) && (
                      <div className="fd-tcc-mini-banner">
                        <span>
                          本机 macOS 缺少被控授权（
                          {[
                            hostStatus.screen_recording_granted === false ? "屏幕录制" : "",
                            hostStatus.accessibility_granted === false ? "辅助功能" : "",
                          ]
                            .filter(Boolean)
                            .join(" / ")}
                          ），其他设备暂无法连入本机
                        </span>
                        <div style={{ display: "flex", gap: 6, flexShrink: 0 }}>
                          <button
                            className="fd-btn-sm"
                            onClick={() => openSettings("host")}
                          >
                            前往开启
                          </button>
                          <button
                            className="fd-btn-sm"
                            title="本次暂不提醒"
                            onClick={() => setTccBannerDismissed(true)}
                          >
                            <X size={12} />
                          </button>
                        </div>
                      </div>
                    )}

                  {/* Real Live Screenshot / Wallpaper Hero Card + Frosted Connection Topology */}
                  <section className="fd-hero-card">
                    <div
                      className={`fd-hero-banner ${
                        connecting || probeVisible ? "probing" : ""
                      } ${!currentDevice.online ? "offline" : ""} ${
                        !currentDevice.online && (currentDevice.mac_addrs?.length ?? 0) > 0
                          ? "wol-ready"
                          : ""
                      }`}
                      onClick={async () => {
                        if (currentDevice.online) {
                          launchDesktop(currentDevice);
                        } else if ((currentDevice.mac_addrs?.length ?? 0) > 0) {
                          try {
                            await invoke("wake_peer_device", {
                              peerId: currentDevice.endpoint_id || currentDevice.id,
                              macAddrs: currentDevice.mac_addrs,
                            });
                            showToast(`已向 ${getDeviceDisplayName(currentDevice)} 发送网络唤醒包`);
                          } catch (e) {
                            showToast(`发送唤醒包失败: ${String(e)}`);
                          }
                        }
                      }}
                    >
                      {activePreview ? (
                        <img
                          src={activePreview.url}
                          alt={getDeviceDisplayName(currentDevice)}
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
                        <button
                          className="fd-preview-refresh"
                          title={
                            currentDevice.online
                              ? "立即刷新远端预览图"
                              : "重新检测设备在线状态"
                          }
                          onClick={(e) => {
                            e.stopPropagation();
                            if (currentDevice.online) {
                              loadDevicePreview(currentDevice, true);
                            } else {
                              refreshDevices();
                            }
                          }}
                        >
                          <RefreshCw
                            size={13}
                            className={
                              previewLoading || (!currentDevice.online && refreshingNodes)
                                ? "fd-spin"
                                : ""
                            }
                          />
                        </button>
                      </div>

                      <div
                        className={`fd-enter-cta ${
                          connecting || probeVisible ? "cta-hidden" : ""
                        }`}
                      >
                        {!currentDevice.online ? (
                          <>
                            <WifiOff size={15} strokeWidth={1.85} />
                            <span>
                              {(currentDevice.mac_addrs?.length ?? 0) > 0
                                ? "设备已离线 · 点击唤醒"
                                : "设备已离线"}
                            </span>
                          </>
                        ) : (
                          <>
                            <span>
                              {!currentDevice.host_ready ? "未启用推流" : "进入桌面"}
                            </span>
                            <span className="fd-enter-arrow">
                              <ArrowRight size={19} strokeWidth={1.85} />
                            </span>
                          </>
                        )}
                      </div>

                      {/* Full-Canvas Frosted Connection Topology (Always-mounted smooth crossfade) */}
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
                                ? `无法接入 ${getDeviceDisplayName(currentDevice)}`
                                : `正在接入 ${getDeviceDisplayName(currentDevice)}`}
                            </span>
                          </div>
                          <span className="fd-c-route-summary fd-mono">
                            {!connectProbe || connectProbe.link_mode === "probing"
                              ? "正在探测路由"
                              : connectProbe.link_mode === "lan"
                              ? `局域网直连${
                                  connectProbe.rtt_ms != null ? ` · ${connectProbe.rtt_ms} ms` : ""
                                }`
                              : connectProbe.link_mode === "tailscale"
                              ? `Tailscale 直连${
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

                        {connectProbe?.status === "error" ? (() => {
                          const errLine = connectProbe.protocol_line || "连接远端桌面失败";
                          const isCertMismatch = errLine.includes("CERT_PIN_MISMATCH");
                          const isPeerUnreachable =
                            !currentDevice.online ||
                            /离线|超时|unreachable|timeout|拒绝连接|Connection refused|未找到|不可达/i.test(
                              errLine
                            );
                          return (
                            <div className="fd-c-error-box">
                              <p className="fd-c-error-text">
                                {errLine.replace(/^CERT_PIN_MISMATCH:\s*/, "")}
                              </p>
                              <div className="fd-c-error-actions">
                                {isCertMismatch ? (
                                  <button
                                    className="fd-btn-sm primary"
                                    onClick={async () => {
                                      try {
                                        await invoke("reset_peer_pinned_cert", {
                                          ip: currentDevice.ip,
                                          mediaPort: currentDevice.media_port,
                                          extraIps: (currentDevice.routes || [])
                                            .map((r) => r.target)
                                            .filter(Boolean),
                                        });
                                        setProbeVisible(false);
                                        showToast("已清除旧证书指纹，正在重新连接配对...");
                                        await launchDesktop(currentDevice);
                                      } catch (e) {
                                        showToast(`重置证书失败: ${String(e)}`);
                                      }
                                    }}
                                  >
                                    重置信任并重新配对
                                  </button>
                                ) : (
                                  <button
                                    className="fd-btn-sm primary"
                                    onClick={() => launchDesktop(currentDevice)}
                                  >
                                    重试连接
                                  </button>
                                )}
                                {!isCertMismatch && !isPeerUnreachable && (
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
                                )}
                                {!isCertMismatch && (
                                  <button
                                    className="fd-btn-sm"
                                    onClick={() => {
                                      setProbeVisible(false);
                                      openSettings("network");
                                    }}
                                  >
                                    <span>检查网络设置</span>
                                  </button>
                                )}
                                <button
                                  className="fd-btn-sm"
                                  onClick={() => setProbeVisible(false)}
                                >
                                  关闭
                                </button>
                              </div>
                            </div>
                          );
                        })() : (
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

                            {/* Filleted Orthogonal Route Tracks (hide Tailscale row if peer has no Tailscale route) */}
                            {(currentDevice.routes?.some((r) => r.kind === "tailscale") ||
                            connectProbe?.link_mode === "tailscale"
                              ? [
                                  { id: "lan", label: "局域网直连", y: 15, match: ["lan"] },
                                  { id: "direct", label: "点对点直连", y: 44, match: ["direct", "p2p", "campus"] },
                                  { id: "tailscale", label: "Tailscale", y: 74, match: ["tailscale"] },
                                  { id: "relay", label: "加密中继", y: 103, match: ["relay"] },
                                ]
                              : [
                                  { id: "lan", label: "局域网直连", y: 20, match: ["lan"] },
                                  { id: "direct", label: "点对点直连", y: 59, match: ["direct", "p2p", "campus"] },
                                  { id: "relay", label: "加密中继", y: 98, match: ["relay"] },
                                ]
                            ).map((lane) => {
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
                              {getDeviceDisplayName(currentDevice).slice(0, 13)}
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

                    {/* Morphing Bottom 44px Strip: Crossfades between 4 Tools and Progress Dock */}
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
                          disabled={!currentDevice.online}
                          title={
                            currentDevice.online
                              ? "浏览与互传远端文件"
                              : "设备离线，上线后可用"
                          }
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
                          disabled={!currentDevice.online}
                          title={
                            !currentDevice.online
                              ? "设备离线，上线后可用"
                              : currentDevice.os === "windows"
                              ? "打开远程 PowerShell 或 WSL2 终端"
                              : "打开远程系统终端"
                          }
                          onClick={() => {
                            if (currentDevice.os === "windows") {
                              setTerminalPopover((v) => !v);
                            } else {
                              openTerminalShell("ssh");
                            }
                          }}
                        >
                          <Terminal size={14.5} strokeWidth={1.7} />
                          <span>
                            {currentDevice.os === "windows" ? "远程终端" : "系统终端"}
                          </span>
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
                          disabled={!currentDevice.online}
                          title={
                            currentDevice.online
                              ? "映射远端服务端口至本机"
                              : "设备离线，上线后可用"
                          }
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
                          {fpsOption}Hz · {chromaSubsampling === "444" ? "4:4:4" : "4:2:0"} ·{" "}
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
                      <div className="fd-section-title">快捷配置</div>
                      <span className="fd-section-meta">
                        <button
                          type="button"
                          className="fd-addr-copy-btn fd-mono"
                          title="点击复制设备地址 / 节点标识"
                          onClick={() => {
                            const val = currentDevice.endpoint_id || currentDevice.ip;
                            navigator.clipboard?.writeText(val).catch(() => {});
                            showToast("已复制设备节点标识");
                          }}
                        >
                          {formatDeviceAddress(currentDevice)}
                        </button>
                        <span>·</span>
                        <span>{currentDevice.codec_summary}</span>
                      </span>
                    </div>
                    <div
                      className={`fd-quick-grid ${
                        currentDevice.os === "windows" ? "cols-2" : "cols-3"
                      }`}
                    >
                      <button
                        className="fd-quick-item"
                        onClick={() => probeCurrentDeviceLatency(currentDevice)}
                      >
                        <div className="fd-quick-head">
                          <strong style={{ fontSize: 13 }}>链路延迟</strong>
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
                        onClick={() => openSettings("stream")}
                      >
                        <div className="fd-quick-head">
                          <strong style={{ fontSize: 13 }}>画质与显示</strong>
                        </div>
                        <span className="fd-quick-sub">
                          {resOption === "match"
                            ? `${screenPx[0]}×${screenPx[1]}`
                            : resOption.replace("x", "×")}{" "}
                          · {fpsOption}Hz{" "}
                          {chromaSubsampling === "444" ? "4:4:4" : "4:2:0"}
                          {colorBitDepth === "auto" ? "" : ` ${colorBitDepth}b`}
                          {currentDevice.os === "windows"
                            ? ` · ${displayModeShortLabel(displayMode)}`
                            : ""}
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
                          <strong style={{ fontSize: 13 }}>端口映射</strong>
                        </div>
                        <span className="fd-quick-sub">
                          {forwards.length > 0
                            ? `已转发 ${forwards.length} 个端口`
                            : "Jupyter / SSH 端口转发"}
                        </span>
                      </button>
                      {currentDevice.os === "windows" && (() => {
                        const unlockKey = (
                          currentDevice.endpoint_id ||
                          currentDevice.name
                        ).toLowerCase();
                        const hasSecret = Boolean(
                          wsConfig.peer_unlock_secrets?.[unlockKey] ||
                            wsConfig.peer_unlock_secrets?.[currentDevice.name.toLowerCase()]
                        );
                        return (
                          <button
                            className="fd-quick-item"
                            onClick={() => {
                              setUnlockModalPeer(currentDevice);
                              setUnlockPwdInput("");
                            }}
                          >
                            <div className="fd-quick-head">
                              <strong style={{ fontSize: 13 }}>免密解锁</strong>
                              <KeyRound size={12.5} strokeWidth={1.8} />
                            </div>
                            <span className="fd-quick-sub">
                              {hasSecret
                                ? wsConfig.auto_unlock_on_connect !== false
                                  ? "已保存 · 自动解锁"
                                  : "已保存 · 手动解锁"
                                : "配置登录密码跳过锁屏"}
                            </span>
                          </button>
                        );
                      })()}
                    </div>
                    {unlockModalPeer &&
                      unlockModalPeer.id === currentDevice.id &&
                      currentDevice.os === "windows" && (() => {
                        const unlockKey = (
                          unlockModalPeer.endpoint_id || unlockModalPeer.name
                        ).toLowerCase();
                        const hasSecret = Boolean(
                          wsConfig.peer_unlock_secrets?.[unlockKey] ||
                            wsConfig.peer_unlock_secrets?.[unlockModalPeer.name.toLowerCase()]
                        );
                        return (
                          <div
                            className="fd-settings-card"
                            style={{ marginTop: 10, padding: "12px 14px" }}
                          >
                            <div
                              style={{
                                display: "flex",
                                alignItems: "center",
                                justifyContent: "space-between",
                                gap: 8,
                                marginBottom: 8,
                              }}
                            >
                              <strong style={{ fontSize: 13 }}>
                                {getDeviceDisplayName(unlockModalPeer)} · 锁屏免密凭据
                              </strong>
                              <button
                                className="fd-btn-sm"
                                onClick={() => {
                                  setUnlockModalPeer(null);
                                  setUnlockPwdInput("");
                                }}
                                title="关闭"
                              >
                                <X size={13} />
                              </button>
                            </div>
                            <p
                              style={{
                                fontSize: 11.5,
                                color: "var(--text-3)",
                                margin: "0 0 10px 0",
                                lineHeight: 1.5,
                              }}
                            >
                              密码仅经本地工作区密钥加密存储并端到端传输，不经中继服务器。
                            </p>
                            <div style={{ display: "flex", gap: 8, alignItems: "center" }}>
                              <input
                                type="password"
                                className="fd-input"
                                style={{ flex: 1, minWidth: 0 }}
                                value={unlockPwdInput}
                                onChange={(e) => setUnlockPwdInput(e.target.value)}
                                onKeyDown={async (e) => {
                                  if (e.key === "Enter" && !unlockSaving && unlockPwdInput) {
                                    e.preventDefault();
                                    setUnlockSaving(true);
                                    try {
                                      const updated = await invoke<WorkspaceConfig>(
                                        "save_peer_unlock_secret",
                                        {
                                          peerKey: unlockKey,
                                          password: unlockPwdInput,
                                        }
                                      );
                                      setWsConfig(updated);
                                      setUnlockPwdInput("");
                                      setUnlockModalPeer(null);
                                      showToast("已加密保存免密解锁凭据");
                                    } catch (err) {
                                      showToast(`保存失败: ${String(err)}`);
                                    } finally {
                                      setUnlockSaving(false);
                                    }
                                  }
                                }}
                                placeholder={
                                  hasSecret
                                    ? "输入新密码更新（留空不改）"
                                    : "输入 Windows 密码或 PIN"
                                }
                              />
                              <button
                                className="fd-btn-primary"
                                disabled={unlockSaving || !unlockPwdInput}
                                onClick={async () => {
                                  setUnlockSaving(true);
                                  try {
                                    const updated = await invoke<WorkspaceConfig>(
                                      "save_peer_unlock_secret",
                                      {
                                        peerKey: unlockKey,
                                        password: unlockPwdInput,
                                      }
                                    );
                                    setWsConfig(updated);
                                    setUnlockPwdInput("");
                                    setUnlockModalPeer(null);
                                    showToast("已加密保存免密解锁凭据");
                                  } catch (e) {
                                    showToast(`保存失败: ${String(e)}`);
                                  } finally {
                                    setUnlockSaving(false);
                                  }
                                }}
                              >
                                {unlockSaving ? "保存中..." : "加密保存"}
                              </button>
                              {hasSecret && (
                                <button
                                  className="fd-btn-sm"
                                  disabled={unlockSaving}
                                  onClick={async () => {
                                    setUnlockSaving(true);
                                    try {
                                      const updated = await invoke<WorkspaceConfig>(
                                        "save_peer_unlock_secret",
                                        {
                                          peerKey: unlockKey,
                                          password: "",
                                        }
                                      );
                                      setWsConfig(updated);
                                      setUnlockPwdInput("");
                                      setUnlockModalPeer(null);
                                      showToast("已清除该设备免密凭据");
                                    } catch (e) {
                                      showToast(`清除失败: ${String(e)}`);
                                    } finally {
                                      setUnlockSaving(false);
                                    }
                                  }}
                                >
                                  清除密码
                                </button>
                              )}
                            </div>
                          </div>
                        );
                      })()}
                  </section>
                </>
              )}
            </div>
          ) : (
            <section className="fd-stage">
              <div className="fd-all-toolbar">
                {(wsConfig.hidden_peers?.length ?? 0) > 0 && (
                  <button
                    className="fd-btn-sm"
                    title="恢复已移除设备"
                    onClick={() => handleRestoreHiddenDevices()}
                  >
                    <RotateCcw size={12} />
                    <span>恢复已移除 ({wsConfig.hidden_peers?.length})</span>
                  </button>
                )}
                <button
                  className="fd-btn-primary"
                  style={{ height: 28, padding: "0 11px", fontSize: 12 }}
                  onClick={() => {
                    setDrawer("workspace");
                    refreshLocalHostStatus();
                    if (wsConfig.passphrase) renderWorkspaceQr();
                  }}
                >
                  <QrCode size={12.5} />
                  <span>添加设备</span>
                </button>
              </div>
              <div className="fd-all-grid">
                {sortedDevices.map((dev) => (
                  <div
                    key={dev.id}
                    className={`fd-all-card ${dev.is_self ? "is-self" : ""} ${
                      !dev.is_self && !dev.online ? "offline" : ""
                    }`}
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
                        gap: 8,
                      }}
                    >
                      <div style={{ display: "flex", alignItems: "center", gap: 8, minWidth: 0 }}>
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
                        <strong
                          style={{
                            fontSize: 14,
                            overflow: "hidden",
                            textOverflow: "ellipsis",
                            whiteSpace: "nowrap",
                          }}
                        >
                          {getDeviceDisplayName(dev)}
                        </strong>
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
                        {dev.is_self ? "本机" : linkLabel(dev)}
                      </span>
                    </div>
                    <div
                      className="fd-mono"
                      style={{ fontSize: 12, color: "var(--text-2)" }}
                    >
                      {formatDeviceAddress(dev)}
                    </div>
                    <div className="fd-all-card-footer">
                      <span
                        style={{
                          fontSize: 12,
                          color: "var(--text-3)",
                          overflow: "hidden",
                          textOverflow: "ellipsis",
                          whiteSpace: "nowrap",
                          flex: 1,
                        }}
                      >
                        {dev.codec_summary}
                      </span>
                      {!dev.is_self && (
                        <button
                          type="button"
                          className="fd-btn-danger-ghost"
                          title={`删除设备「${getDeviceDisplayName(dev)}」`}
                          onClick={(e) => {
                            e.stopPropagation();
                            setDeleteTarget(dev);
                          }}
                        >
                          <Trash2 size={12.5} />
                          <span>删除</span>
                        </button>
                      )}
                    </div>
                  </div>
                ))}
              </div>

              {(wsConfig.hidden_peers?.length ?? 0) > 0 && (
                <div className="fd-hidden-peers-section">
                  <div className="fd-section-head" style={{ marginBottom: 8 }}>
                    <div className="fd-section-title" style={{ fontSize: 12.5 }}>
                      已移除设备（{wsConfig.hidden_peers?.length}）
                    </div>
                    <button
                      className="fd-btn-sm"
                      onClick={() => handleRestoreHiddenDevices()}
                    >
                      <RotateCcw size={11.5} />
                      <span>全部恢复</span>
                    </button>
                  </div>
                  <div className="fd-hidden-peers-list">
                    {(wsConfig.hidden_peers || []).map((hp) => (
                      <div
                        key={`${hp.id}-${hp.name}`}
                        className="fd-hidden-peer-chip"
                      >
                        <span style={{ fontWeight: 500 }}>{hp.name}</span>
                        <button
                          className="fd-btn-sm"
                          style={{ height: 22, padding: "0 8px", fontSize: 11 }}
                          onClick={() =>
                            handleRestoreHiddenDevices(hp.name, hp.name)
                          }
                        >
                          <RotateCcw size={10.5} />
                          <span>恢复</span>
                        </button>
                      </div>
                    ))}
                  </div>
                </div>
              )}
            </section>
          )}
        </div>

        {/* Slide-Over Drawers */}
        <div
          className={`fd-drawer-mask ${
            drawer ? "open" : renderedDrawer ? "closing" : "idle"
          }`}
          onClick={() => setDrawer(null)}
        >
          <div
            className={`fd-drawer ${
              renderedDrawer === "settings"
                ? "wide"
                : renderedDrawer === "clipboard"
                ? "clip-drawer"
                : ""
            }`}
            onClick={(e) => e.stopPropagation()}
          >
            {renderedDrawer === "settings" && (
              <>
                <div className="fd-drawer-header">
                  <span className="fd-drawer-title">设置</span>
                  <button className="fd-btn-sm" onClick={() => setDrawer(null)}>
                    <X size={13} />
                  </button>
                </div>

                <LiquidTabs
                  size="sm"
                  fullWidth
                  className="fd-settings-lg-tabs"
                  ariaLabel="设置分组"
                  activeId={settingsTab}
                  items={[
                    { id: "stream", label: "显示" },
                    { id: "appearance", label: "外观" },
                    { id: "input", label: "操控" },
                    { id: "host", label: "本机" },
                    { id: "network", label: "网络" },
                  ]}
                  onSelect={(id) => {
                    const next = id as SettingsTab;
                    setSettingsTab(next);
                    if (next === "host" || next === "network") {
                      refreshLocalHostStatus();
                    }
                  }}
                />

                <div className="fd-settings-scroll">
                  {settingsTab === "stream" && (
                    <>
                      <div className="fd-settings-group">
                        <span className="fd-settings-group-title">快捷组合</span>
                        <div className="fd-combo-grid">
                          <button
                            type="button"
                            className={`fd-combo-pill ${
                              activeComboId === "office" ? "active" : ""
                            }`}
                            onClick={() => applyComboPreset("office")}
                          >
                            <span className="fd-combo-title">办公原色</span>
                            <span className="fd-combo-desc">4:4:4 · 120Hz · 自动码率</span>
                          </button>
                          <button
                            type="button"
                            className={`fd-combo-pill ${
                              activeComboId === "smooth" ? "active" : ""
                            }`}
                            onClick={() => applyComboPreset("smooth")}
                          >
                            <span className="fd-combo-title">省流流畅</span>
                            <span className="fd-combo-desc">4:2:0 · 60Hz · 弱网省流</span>
                          </button>
                          <button
                            type="button"
                            className={`fd-combo-pill ${
                              activeComboId === "esports" ? "active" : ""
                            }`}
                            onClick={() => applyComboPreset("esports")}
                          >
                            <span className="fd-combo-title">高刷电竞</span>
                            <span className="fd-combo-desc">4:2:0 8b · 144Hz · 80M</span>
                          </button>
                          <button
                            type="button"
                            className={`fd-combo-pill ${
                              activeComboId === "cinema" ? "active" : ""
                            }`}
                            onClick={() => applyComboPreset("cinema")}
                          >
                            <span className="fd-combo-title">影院 10-bit</span>
                            <span className="fd-combo-desc">4:2:0 10b · 60Hz · 60M</span>
                          </button>
                        </div>
                      </div>

                      <div className="fd-settings-group">
                        <span className="fd-settings-group-title">画质与编码</span>
                        <div className="fd-settings-card">
                          <div className="fd-settings-item col">
                            <div
                              style={{
                                display: "flex",
                                alignItems: "center",
                                justifyContent: "space-between",
                                gap: 8,
                              }}
                            >
                              <span>刷新率</span>
                              <span className="fd-settings-sub fd-mono">
                                {fpsOption} Hz · Win 最高 144 / Mac 最高 120
                              </span>
                            </div>
                            <LiquidTabs
                              size="xs"
                              fullWidth
                              className="fd-mono"
                              ariaLabel="刷新率"
                              activeId={String(fpsOption)}
                              items={[30, 60, 90, 120, 144].map((hz) => ({
                                id: String(hz),
                                label: `${hz}`,
                                title: `${hz} Hz`,
                              }))}
                              onSelect={(id) => {
                                const nextFps = Number(id);
                                setFpsOption(nextFps);
                                if (chromaSubsampling === "420" && nextFps >= 120) {
                                  setPreset("low_latency_gaming");
                                }
                              }}
                            />
                          </div>

                          <div className="fd-settings-item">
                            <div className="fd-settings-copy">
                              <span>色彩采样</span>
                              <span className="fd-settings-sub">
                                4:4:4 字迹零彩边；4:2:0 省带宽更易跑满高刷
                              </span>
                            </div>
                            <LiquidTabs
                              size="xs"
                              ariaLabel="色彩采样"
                              activeId={chromaSubsampling}
                              items={[
                                { id: "444", label: "4:4:4 原生" },
                                { id: "420", label: "4:2:0 流畅" },
                              ]}
                              onSelect={(id) =>
                                applyColorPreferences(
                                  id as ChromaSubsampling,
                                  colorBitDepth
                                )
                              }
                            />
                          </div>

                          <div className="fd-settings-item">
                            <div className="fd-settings-copy">
                              <span>色深位深</span>
                              <span className="fd-settings-sub">
                                10-bit 渐变顺滑无断层，8-bit 硬件兼容性最好
                              </span>
                            </div>
                            <LiquidTabs
                              size="xs"
                              ariaLabel="色深位深"
                              activeId={colorBitDepth}
                              items={[
                                { id: "auto", label: "自动", disabled: wsSaving },
                                { id: "10", label: "10-bit", disabled: wsSaving },
                                { id: "8", label: "8-bit", disabled: wsSaving },
                              ]}
                              onSelect={(id) =>
                                applyColorPreferences(
                                  chromaSubsampling,
                                  id as ColorBitDepth
                                )
                              }
                            />
                          </div>

                          <div className="fd-settings-item">
                            <div className="fd-settings-copy">
                              <span>默认分辨率</span>
                              <span className="fd-settings-sub">
                                本机 {screenPx[0]}×{screenPx[1]}
                              </span>
                            </div>
                            <select
                              className="fd-select"
                              value={resOption}
                              onChange={(e) => setResOption(e.target.value)}
                            >
                              <option value="match">匹配本机</option>
                              <option value="3840x2160">3840×2160 (4K)</option>
                              <option value="2560x1600">2560×1600</option>
                              <option value="2560x1440">2560×1440 (2K)</option>
                              <option value="1920x1200">1920×1200</option>
                              <option value="1920x1080">1920×1080</option>
                            </select>
                          </div>

                          <div className="fd-settings-item">
                            <div className="fd-settings-copy">
                              <span>码率上限</span>
                              <span className="fd-settings-sub">
                                自动按链路实时自适应
                              </span>
                            </div>
                            <select
                              className="fd-select"
                              value={bitrateOption}
                              onChange={(e) => setBitrateOption(Number(e.target.value))}
                            >
                              <option value={0}>自动</option>
                              <option value={200000}>200 Mbps</option>
                              <option value={160000}>160 Mbps（推荐）</option>
                              <option value={120000}>120 Mbps</option>
                              <option value={80000}>80 Mbps</option>
                              <option value={60000}>60 Mbps</option>
                              <option value={40000}>40 Mbps</option>
                              <option value={25000}>25 Mbps</option>
                              <option value={15000}>15 Mbps（省流）</option>
                            </select>
                          </div>
                        </div>

                        <div className="fd-settings-card fd-pro-disclosure-card">
                          <button
                            type="button"
                            className="fd-pro-disclosure-head"
                            aria-expanded={proCodecOpen}
                            onClick={() => setProCodecOpen((v) => !v)}
                          >
                            <span className="fd-pro-disclosure-title">专业编解码规则</span>
                            <span className="fd-pro-disclosure-right">
                              <span
                                className={`fd-status-chip ${
                                  hasCustomProCodec ? "ok" : ""
                                }`}
                              >
                                {hasCustomProCodec ? "自定义" : "自动"}
                              </span>
                              <ChevronDown
                                size={13}
                                className={`cc-more-chev ${proCodecOpen ? "open" : ""}`}
                              />
                            </span>
                          </button>

                          <div className={`fd-collapse ${proCodecOpen ? "" : "closed"}`}>
                            <div className="fd-collapse-inner">
                              <div className="fd-pro-disclosure-body">
                                <div className="fd-settings-item">
                                  <div className="fd-settings-copy">
                                    <span>视频编码</span>
                                    <span className="fd-settings-sub">
                                      不支持的编码将自动回落
                                    </span>
                                  </div>
                                  <select
                                    className="fd-select"
                                    value={proCodec}
                                    disabled={wsSaving}
                                    onChange={(e) =>
                                      patchWorkspaceToggle({
                                        preferred_codec: e.target.value,
                                      })
                                    }
                                  >
                                    <option value="auto">自动</option>
                                    <option value="hevc">HEVC (H.265)</option>
                                    <option value="h264">H.264 (AVC)</option>
                                    <option value="av1">AV1</option>
                                  </select>
                                </div>

                                <div className="fd-settings-item">
                                  <div className="fd-settings-copy">
                                    <span>色彩范围</span>
                                    <span className="fd-settings-sub">
                                      全范围文字对比更锐利
                                    </span>
                                  </div>
                                  <LiquidTabs
                                    size="xs"
                                    ariaLabel="色彩范围"
                                    activeId={proFullRange ? "full" : "limited"}
                                    items={[
                                      { id: "full", label: "全范围", disabled: wsSaving },
                                      { id: "limited", label: "标准", disabled: wsSaving },
                                    ]}
                                    onSelect={(id) =>
                                      patchWorkspaceToggle({
                                        color_full_range: id === "full",
                                      })
                                    }
                                  />
                                </div>

                                <div className="fd-settings-item">
                                  <div className="fd-settings-copy">
                                    <span>抗丢包 FEC</span>
                                    <span className="fd-settings-sub">
                                      弱网丢包快速纠错保护
                                    </span>
                                  </div>
                                  <LiquidTabs
                                    size="xs"
                                    ariaLabel="抗丢包 FEC"
                                    activeId={String(proFec)}
                                    items={[
                                      { id: "0", label: "关闭", disabled: wsSaving },
                                      { id: "8", label: "轻度", disabled: wsSaving },
                                      { id: "4", label: "均衡", disabled: wsSaving },
                                      { id: "2", label: "强", disabled: wsSaving },
                                    ]}
                                    onSelect={(id) =>
                                      patchWorkspaceToggle({
                                        fec_group_size: Number(id),
                                      })
                                    }
                                  />
                                </div>

                                <div className="fd-settings-item">
                                  <div className="fd-settings-copy">
                                    <span>动态帧率 VFR</span>
                                    <span className="fd-settings-sub">
                                      静止画面降帧省带宽
                                    </span>
                                  </div>
                                  <button
                                    type="button"
                                    className={`fd-switch ${proVfr ? "on" : ""}`}
                                    disabled={wsSaving}
                                    onClick={() =>
                                      patchWorkspaceToggle({
                                        vfr_enabled: !proVfr,
                                      })
                                    }
                                  />
                                </div>

                                {hasCustomProCodec && (
                                  <div className="fd-pro-reset-row">
                                    <button
                                      type="button"
                                      className="fd-link-reset-btn"
                                      disabled={wsSaving}
                                      onClick={() =>
                                        patchWorkspaceToggle({
                                          preferred_codec: "auto",
                                          color_full_range: true,
                                          fec_group_size: 4,
                                          vfr_enabled: false,
                                        })
                                      }
                                    >
                                      恢复默认
                                    </button>
                                  </div>
                                )}
                              </div>
                            </div>
                          </div>
                        </div>
                      </div>

                      <div className="fd-settings-group">
                        <span className="fd-settings-group-title">远端显示</span>
                        <div className="fd-settings-card">
                          <div className="fd-settings-item">
                            <div className="fd-settings-copy">
                              <span>系统缩放 (DPI)</span>
                              <span className="fd-settings-sub">
                                Windows 被控端文字缩放比例
                              </span>
                            </div>
                            <select
                              className="fd-select"
                              value={dpiOption}
                              onChange={(e) => setDpiOption(Number(e.target.value))}
                            >
                              <option value={0}>自动</option>
                              <option value={100}>100%</option>
                              <option value={125}>125%</option>
                              <option value={150}>150%</option>
                              <option value={175}>175%</option>
                              <option value={200}>200%</option>
                            </select>
                          </div>

                          <div className="fd-settings-item col">
                            <div className="fd-settings-copy">
                              <span>默认显示模式</span>
                              <span className="fd-settings-sub">
                                仅 Windows 被控端，串流中可热切
                              </span>
                            </div>
                            <div className="fd-mode-list">
                              <button
                                type="button"
                                className={`fd-mode-option ${
                                  displayMode === "super_screen" ? "active" : ""
                                }`}
                                onClick={() => {
                                  setDisplayMode("super_screen");
                                  patchWorkspaceToggle({
                                    default_display_mode: "super_screen",
                                  });
                                }}
                              >
                                <div className="fd-mode-copy">
                                  <span className="fd-mode-title">超级屏</span>
                                  <span className="fd-mode-desc">
                                    独享虚拟屏，远端物理屏熄灭防窥
                                  </span>
                                </div>
                                {displayMode === "super_screen" && (
                                  <Check size={14} className="fd-route-check" />
                                )}
                              </button>

                              <button
                                type="button"
                                className={`fd-mode-option ${
                                  displayMode === "physical" ||
                                  displayMode === "physical_privacy"
                                    ? "active"
                                    : ""
                                }`}
                                onClick={() => {
                                  setDisplayMode("physical_privacy");
                                  patchWorkspaceToggle({
                                    default_display_mode: "physical_privacy",
                                  });
                                }}
                              >
                                <div className="fd-mode-copy">
                                  <span className="fd-mode-title">物理屏</span>
                                  <span className="fd-mode-desc">
                                    同步真实显示器，顶栏盾牌可开关防窥
                                  </span>
                                </div>
                                {(displayMode === "physical" ||
                                  displayMode === "physical_privacy") && (
                                  <Check size={14} className="fd-route-check" />
                                )}
                              </button>

                              <button
                                type="button"
                                className="cc-more-toggle fd-mode-more-btn"
                                onClick={() => setMoreModesOpen((v) => !v)}
                              >
                                <span>更多模式</span>
                                <ChevronDown
                                  size={12.5}
                                  className={`cc-more-chev ${moreModesOpen ? "open" : ""}`}
                                />
                              </button>
                              <div
                                className={`fd-collapse ${
                                  moreModesOpen ? "" : "closed"
                                }`}
                              >
                                <div className="fd-collapse-inner">
                                  <button
                                    type="button"
                                    className={`fd-mode-option ${
                                      displayMode === "virtual_extended" ? "active" : ""
                                    }`}
                                    onClick={() => {
                                      setDisplayMode("virtual_extended");
                                      patchWorkspaceToggle({
                                        default_display_mode: "virtual_extended",
                                      });
                                    }}
                                  >
                                    <div className="fd-mode-copy">
                                      <span className="fd-mode-title">虚拟扩展屏</span>
                                      <span className="fd-mode-desc">
                                        物理屏亮屏并新增独立虚拟屏
                                      </span>
                                    </div>
                                    {displayMode === "virtual_extended" && (
                                      <Check size={14} className="fd-route-check" />
                                    )}
                                  </button>
                                </div>
                              </div>
                            </div>
                          </div>
                        </div>
                      </div>
                    </>
                  )}

                  {settingsTab === "appearance" && (
                    <>
                      <div className="fd-settings-group">
                        <span className="fd-settings-group-title">主题模式</span>
                        <div className="fd-settings-card">
                          <div className="fd-settings-item">
                            <div className="fd-settings-copy">
                              <span>颜色主题</span>
                              <span className="fd-settings-sub">
                                主窗口与远控顶栏自动同步
                              </span>
                            </div>
                            <LiquidTabs
                              size="xs"
                              ariaLabel="颜色主题"
                              activeId={themeMode}
                              items={[
                                {
                                  id: "system",
                                  label: (
                                    <span className="lg-tab-ic">
                                      <SunMoon size={12} />
                                      自动
                                    </span>
                                  ),
                                },
                                {
                                  id: "light",
                                  label: (
                                    <span className="lg-tab-ic">
                                      <Sun size={12} />
                                      浅色
                                    </span>
                                  ),
                                },
                                {
                                  id: "dark",
                                  label: (
                                    <span className="lg-tab-ic">
                                      <Moon size={12} />
                                      深色
                                    </span>
                                  ),
                                },
                              ]}
                              onSelect={(id) => onChangeTheme(id as ThemeMode)}
                            />
                          </div>
                        </div>
                      </div>

                      <div className="fd-settings-group">
                        <span className="fd-settings-group-title">个性化强调色</span>
                        <div className="fd-settings-card">
                          <div className="fd-settings-item col">
                            <div className="fd-accent-meta-row">
                              <span style={{ fontWeight: 520 }}>主题强调色</span>
                              <div style={{ display: "inline-flex", alignItems: "center", gap: 8 }}>
                                <span className="fd-accent-hex-chip fd-mono">
                                  {resolveAccentHex(accentColor, resolvedTheme)}
                                </span>
                                {normalizeAccent(accentColor) !== "blue" && (
                                  <button
                                    type="button"
                                    className="fd-link-reset-btn"
                                    onClick={() => onChangeAccent("blue")}
                                  >
                                    恢复默认
                                  </button>
                                )}
                              </div>
                            </div>
                            <div className="fd-accent-grid">
                              {ACCENT_PRESETS.map((p) => {
                                const swatchHex =
                                  resolvedTheme === "dark" ? p.dark : p.light;
                                const active = normalizeAccent(accentColor) === p.id;
                                return (
                                  <button
                                    key={p.id}
                                    type="button"
                                    title={p.name}
                                    aria-label={p.name}
                                    className={`fd-accent-swatch ${active ? "active" : ""}`}
                                    style={{ background: swatchHex }}
                                    onClick={() => onChangeAccent(p.id)}
                                  >
                                    {active && (
                                      <Check
                                        size={13}
                                        strokeWidth={2.5}
                                        color={readableAccentFg(swatchHex)}
                                      />
                                    )}
                                  </button>
                                );
                              })}
                              <label
                                className={`fd-accent-custom ${
                                  normalizeAccent(accentColor).startsWith("#")
                                    ? "active"
                                    : ""
                                }`}
                                title="自定义任意色彩"
                              >
                                <span
                                  className="fd-accent-custom-inner"
                                  style={{
                                    background: normalizeAccent(accentColor).startsWith("#")
                                      ? normalizeAccent(accentColor)
                                      : "var(--bg-surface)",
                                  }}
                                />
                                <input
                                  type="color"
                                  aria-label="自定义强调色"
                                  value={resolveAccentHex(accentColor, resolvedTheme)}
                                  onChange={(e) => onChangeAccent(e.target.value)}
                                />
                              </label>
                            </div>
                            <span className="fd-settings-sub">
                              作用于进入桌面主按钮、开关、选中状态及远控控制中心；支持同步保存。
                            </span>
                          </div>

                          <div className="fd-settings-item col">
                            <span style={{ fontSize: 11.5, color: "var(--text-3)" }}>
                              实时效果预览
                            </span>
                            <div className="fd-accent-preview-strip">
                              <span className="fd-accent-preview-pill">
                                <span className="fd-accent-preview-dot" />
                                P2P 直连就绪
                              </span>
                              <div style={{ display: "inline-flex", alignItems: "center", gap: 8 }}>
                                <span className="fd-btn-sm primary" style={{ pointerEvents: "none" }}>
                                  进入桌面
                                </span>
                                <span
                                  className="fd-switch on"
                                  aria-hidden="true"
                                  style={{ pointerEvents: "none" }}
                                />
                              </div>
                            </div>
                          </div>
                        </div>
                      </div>
                    </>
                  )}

                  {settingsTab === "input" && (
                    <>
                      <div className="fd-settings-group">
                        <span className="fd-settings-group-title">键鼠操控</span>
                        <div className="fd-settings-card">
                          <div className="fd-settings-item">
                            <div className="fd-settings-copy">
                              <span>鼠标模式</span>
                              <span className="fd-settings-sub">
                                办公选自由绝对，3D 视角选相对锁定
                              </span>
                            </div>
                            <LiquidTabs
                              size="xs"
                              ariaLabel="鼠标模式"
                              activeId={mouseMode}
                              items={[
                                { id: "free_absolute", label: "自由绝对" },
                                { id: "locked_relative", label: "相对锁定" },
                              ]}
                              onSelect={(id) => setMouseMode(id as MouseMode)}
                            />
                          </div>

                          <div className="fd-settings-item">
                            <div className="fd-settings-copy">
                              <span>快捷键映射</span>
                              <span className="fd-settings-sub">
                                Mac ↔ Windows 智能转换常用快捷键
                              </span>
                            </div>
                            <LiquidTabs
                              size="xs"
                              ariaLabel="快捷键映射"
                              activeId={keymapMode}
                              items={[
                                { id: "office_smart", label: "办公智能" },
                                { id: "passthrough", label: "物理直通" },
                              ]}
                              onSelect={(id) => setKeymapMode(id as KeymapMode)}
                            />
                          </div>
                        </div>
                      </div>

                      <div className="fd-settings-group">
                        <span className="fd-settings-group-title">协作与解锁</span>
                        <div className="fd-settings-card">
                          <div className="fd-settings-item">
                            <div className="fd-settings-copy">
                              <span>连接时自动解锁</span>
                              <span className="fd-settings-sub">
                                已存密码的 Windows 锁屏自动解锁
                              </span>
                            </div>
                            <button
                              className={`fd-switch ${
                                wsConfig.auto_unlock_on_connect !== false ? "on" : ""
                              }`}
                              onClick={() =>
                                patchWorkspaceToggle({
                                  auto_unlock_on_connect:
                                    wsConfig.auto_unlock_on_connect === false,
                                })
                              }
                            />
                          </div>

                          <div className="fd-settings-item">
                            <div className="fd-settings-copy">
                              <span>剪贴板自动同步</span>
                              <span className="fd-settings-sub">
                                实时同步跨机文字与截图
                              </span>
                            </div>
                            <button
                              className={`fd-switch ${!clipPaused ? "on" : ""}`}
                              onClick={() => toggleClipPaused()}
                            />
                          </div>

                          <div className="fd-settings-item">
                            <div className="fd-settings-copy">
                              <span>剪贴板记录</span>
                              <span className="fd-settings-sub">
                                查看或重发最近复制内容
                              </span>
                            </div>
                            <button
                              className="fd-btn-sm"
                              onClick={() => {
                                setDrawer("clipboard");
                                loadClipboardDrawer();
                              }}
                            >
                              <ClipboardList size={12} />
                              <span>查看</span>
                            </button>
                          </div>
                        </div>
                      </div>
                    </>
                  )}

                  {settingsTab === "host" && (
                    <>
                      <div className="fd-settings-group">
                        <span className="fd-settings-group-title">本机身份</span>
                        <div className="fd-settings-card">
                          <div className="fd-settings-item">
                            <div className="fd-settings-copy">
                              <span>允许连入本机</span>
                              <span className="fd-settings-sub">
                                关闭后仅作为主控端
                              </span>
                            </div>
                            <button
                              className={`fd-switch ${wsConfig.host_mode_enabled ? "on" : ""}`}
                              onClick={() =>
                                patchWorkspaceToggle({
                                  host_mode_enabled: !wsConfig.host_mode_enabled,
                                })
                              }
                            />
                          </div>

                          <div className="fd-settings-item col">
                            <div className="fd-settings-copy">
                              <span>设备名称</span>
                              <span className="fd-settings-sub">
                                在其他设备列表中显示
                              </span>
                            </div>
                            <div style={{ display: "flex", gap: 6 }}>
                              <input
                                className="fd-input"
                                style={{ flex: 1, minWidth: 0 }}
                                value={wsConfig.device_name}
                                onChange={(e) =>
                                  setWsConfig((c) => ({
                                    ...c,
                                    device_name: e.target.value,
                                  }))
                                }
                              />
                              <button
                                className="fd-btn-sm"
                                disabled={wsSaving}
                                onClick={() =>
                                  patchWorkspaceToggle({
                                    device_name: wsConfig.device_name,
                                  })
                                }
                              >
                                保存
                              </button>
                            </div>
                          </div>
                        </div>
                      </div>

                      <div className="fd-settings-group">
                        <span className="fd-settings-group-title">本机服务</span>
                        <div className="fd-settings-card">
                          <div className="fd-settings-item">
                            <div className="fd-settings-copy">
                              <span>后台服务与画面引擎</span>
                              <span className="fd-settings-sub">
                                {hostStatus?.sidecar_ready && hostStatus?.media_ready
                                  ? `守护与编码就绪 · 端口 ${hostStatus.media_port}`
                                  : !wsConfig.host_mode_enabled
                                  ? "允许连入已关闭"
                                  : "正在初始化后台服务"}
                              </span>
                            </div>
                            <div style={{ display: "flex", alignItems: "center", gap: 6, flexShrink: 0 }}>
                              <span
                                className={`fd-status-chip ${
                                  hostStatus?.sidecar_ready && hostStatus?.media_ready
                                    ? "ok"
                                    : ""
                                }`}
                              >
                                {hostStatus?.sidecar_ready && hostStatus?.media_ready
                                  ? "运行中"
                                  : "启动中"}
                              </span>
                              <button
                                className="fd-btn-sm"
                                disabled={restartingService}
                                title="重启本机后台服务"
                                onClick={() => handleRestartHostService()}
                              >
                                <RefreshCw
                                  size={11.5}
                                  className={restartingService ? "fd-spin" : ""}
                                />
                                <span>{restartingService ? "重启中" : "重启"}</span>
                              </button>
                            </div>
                          </div>

                          <div className="fd-settings-item">
                            <div className="fd-settings-copy">
                              <span>开机自启</span>
                              <span className="fd-settings-sub">
                                登录后自动后台就绪
                              </span>
                            </div>
                            <button
                              className={`fd-switch ${
                                hostStatus?.autostart_enabled ? "on" : ""
                              }`}
                              disabled={autostartSaving}
                              onClick={() =>
                                handleToggleAutostart(!hostStatus?.autostart_enabled)
                              }
                            />
                          </div>
                        </div>
                      </div>

                      {hostStatus?.os === "macos" && (
                        <div className="fd-settings-group">
                          <span className="fd-settings-group-title">macOS 系统授权</span>
                          <div className="fd-settings-card">
                            <div className="fd-settings-item">
                              <div className="fd-settings-copy">
                                <span>屏幕录制</span>
                                <span className="fd-settings-sub">
                                  被远控时传输画面
                                </span>
                              </div>
                              {hostStatus.screen_recording_granted ? (
                                <span className="fd-perm-ok">已开启 ✓</span>
                              ) : (
                                <button
                                  className="fd-btn-sm"
                                  onClick={() =>
                                    invoke("open_system_permission", {
                                      kind: "screen",
                                    }).catch(() => {})
                                  }
                                >
                                  前往开启
                                </button>
                              )}
                            </div>

                            <div className="fd-settings-item">
                              <div className="fd-settings-copy">
                                <span>辅助功能</span>
                                <span className="fd-settings-sub">
                                  被远控时响应键鼠输入
                                </span>
                              </div>
                              {hostStatus.accessibility_granted ? (
                                <span className="fd-perm-ok">已开启 ✓</span>
                              ) : (
                                <button
                                  className="fd-btn-sm"
                                  onClick={() =>
                                    invoke("open_system_permission", {
                                      kind: "accessibility",
                                    }).catch(() => {})
                                  }
                                >
                                  前往开启
                                </button>
                              )}
                            </div>

                            {(!hostStatus.screen_recording_granted ||
                              !hostStatus.accessibility_granted) && (
                              <div className="fd-settings-item">
                                <span className="fd-settings-sub" style={{ flex: 1 }}>
                                  勾选 FastDesk 后需重启生效
                                </span>
                                <button
                                  className="fd-btn-primary"
                                  style={{ height: 27, fontSize: 11.5 }}
                                  onClick={() =>
                                    invoke("relaunch_app").catch((e) =>
                                      showToast(`重启失败: ${String(e)}`)
                                    )
                                  }
                                >
                                  <RefreshCw size={11.5} />
                                  <span>重启生效</span>
                                </button>
                              </div>
                            )}
                          </div>
                        </div>
                      )}

                      <div className="fd-settings-group">
                        <span className="fd-settings-group-title">安全与配对</span>
                        <div className="fd-settings-card">
                          <div className="fd-settings-item">
                            <div className="fd-settings-copy">
                              <span>仅限白名单连入</span>
                              <span className="fd-settings-sub">
                                仅接受已配对设备连接
                              </span>
                            </div>
                            <button
                              className={`fd-switch ${
                                wsConfig.strict_peer_allowlist ? "on" : ""
                              }`}
                              onClick={() =>
                                patchWorkspaceToggle({
                                  strict_peer_allowlist: !wsConfig.strict_peer_allowlist,
                                })
                              }
                            />
                          </div>

                          <div className="fd-settings-item col">
                            <div
                              style={{
                                display: "flex",
                                justifyContent: "space-between",
                                alignItems: "center",
                                gap: 8,
                              }}
                            >
                              <span style={{ fontWeight: 500 }}>
                                已配对设备（{wsConfig.known_peers.length}）
                              </span>
                              <button
                                className="fd-btn-sm"
                                onClick={() => {
                                  setDrawer("workspace");
                                  if (wsConfig.passphrase) renderWorkspaceQr();
                                }}
                              >
                                <QrCode size={11.5} />
                                <span>添加设备</span>
                              </button>
                            </div>
                            {wsConfig.known_peers.length === 0 ? (
                              <span className="fd-settings-sub">
                                暂无跨网配对设备
                              </span>
                            ) : (
                              <div style={{ display: "flex", flexDirection: "column", gap: 5 }}>
                                {wsConfig.known_peers.map((kp) => (
                                  <div key={kp.endpoint_id} className="fd-peer-mgmt-row">
                                    <div style={{ minWidth: 0, flex: 1 }}>
                                      <div
                                        style={{
                                          fontWeight: 550,
                                          overflow: "hidden",
                                          textOverflow: "ellipsis",
                                          whiteSpace: "nowrap",
                                        }}
                                      >
                                        {wsConfig.peer_aliases?.[
                                          kp.endpoint_id.toLowerCase()
                                        ]?.trim() ||
                                          wsConfig.peer_aliases?.[
                                            kp.name.toLowerCase()
                                          ]?.trim() ||
                                          kp.name}
                                      </div>
                                      <div className="fd-mono fd-settings-sub">
                                        {kp.os} · {kp.endpoint_id.slice(0, 8)}…
                                        {kp.endpoint_id.slice(-4)}
                                      </div>
                                    </div>
                                    <button
                                      className="fd-btn-sm"
                                      title="移除该设备"
                                      onClick={() =>
                                        handleRemoveKnownPeer(kp.endpoint_id, kp.name)
                                      }
                                    >
                                      <Trash2 size={11.5} />
                                    </button>
                                  </div>
                                ))}
                              </div>
                            )}
                          </div>

                          {(wsConfig.hidden_peers?.length ?? 0) > 0 && (
                            <div className="fd-settings-item">
                              <div className="fd-settings-copy">
                                <span>已移除设备（{wsConfig.hidden_peers?.length}）</span>
                                <span className="fd-settings-sub">
                                  已隐藏的局域网或同组设备
                                </span>
                              </div>
                              <button
                                className="fd-btn-sm"
                                onClick={() => handleRestoreHiddenDevices()}
                              >
                                <RotateCcw size={11.5} />
                                <span>全部恢复</span>
                              </button>
                            </div>
                          )}
                        </div>
                      </div>
                    </>
                  )}

                  {settingsTab === "network" && (
                    <>
                      <div className="fd-settings-group">
                        <span className="fd-settings-group-title">中继加速</span>
                        <div className="fd-settings-card">
                          <div className="fd-settings-item col">
                            <div
                              style={{
                                display: "flex",
                                justifyContent: "space-between",
                                alignItems: "center",
                                gap: 8,
                              }}
                            >
                              <span style={{ fontWeight: 500 }}>中继状态</span>
                              <span
                                className={`fd-status-chip ${
                                  wsConfig.relay_url.trim() && !wsConfig.direct_only
                                    ? "ok"
                                    : ""
                                }`}
                              >
                                {wsConfig.direct_only
                                  ? "已禁用"
                                  : wsConfig.relay_url.trim()
                                  ? "私有中继"
                                  : "默认中继"}
                              </span>
                            </div>

                            {wsConfig.relay_url.trim() ? (
                              <>
                                <span
                                  className="fd-mono fd-settings-sub"
                                  style={{ wordBreak: "break-all" }}
                                >
                                  {wsConfig.relay_url}
                                </span>
                                <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
                                  <button
                                    className="fd-btn-sm"
                                    onClick={async () => {
                                      try {
                                        const uri = await invoke<string>("export_relay_uri");
                                        await navigator.clipboard.writeText(uri);
                                        showToast("已复制中继码");
                                      } catch (e) {
                                        showToast(`复制失败: ${String(e)}`);
                                      }
                                    }}
                                  >
                                    <Copy size={11.5} />
                                    <span>分享中继码</span>
                                  </button>
                                  <button
                                    className="fd-btn-sm"
                                    disabled={wsSaving}
                                    onClick={() =>
                                      patchWorkspaceToggle({
                                        relay_url: "",
                                        rendezvous_url: "",
                                        invite_code: "",
                                      })
                                    }
                                  >
                                    <span>恢复默认</span>
                                  </button>
                                </div>
                              </>
                            ) : (
                              <span className="fd-settings-sub">
                                支持粘贴自建私有中继码一键接入加速。
                              </span>
                            )}

                            <div style={{ display: "flex", gap: 6 }}>
                              <input
                                className="fd-input fd-mono"
                                style={{ flex: 1, minWidth: 0 }}
                                value={relayImportText}
                                onChange={(e) => setRelayImportText(e.target.value)}
                                onKeyDown={(e) => {
                                  if (e.key === "Enter" && relayImportText.trim()) {
                                    quickImportPairCode(relayImportText);
                                  }
                                }}
                                placeholder="粘贴 fastdesk://relay?..."
                              />
                              <button
                                className="fd-btn-primary"
                                style={{ height: 30, fontSize: 12 }}
                                disabled={quickJoining || !relayImportText.trim()}
                                onClick={() => quickImportPairCode(relayImportText)}
                              >
                                加入
                              </button>
                            </div>
                          </div>
                        </div>
                      </div>

                      <div className="fd-settings-group">
                        <span className="fd-settings-group-title">连接策略</span>
                        <div className="fd-settings-card">
                          <div className="fd-settings-item">
                            <div className="fd-settings-copy">
                              <span>局域网发现</span>
                              <span className="fd-settings-sub">
                                自动发现同网段同组设备
                              </span>
                            </div>
                            <button
                              className={`fd-switch ${wsConfig.enable_lan_mdns ? "on" : ""}`}
                              onClick={() =>
                                patchWorkspaceToggle({
                                  enable_lan_mdns: !wsConfig.enable_lan_mdns,
                                })
                              }
                            />
                          </div>

                          <div className="fd-settings-item">
                            <div className="fd-settings-copy">
                              <span>更优链路自动切换</span>
                              <span className="fd-settings-sub">
                                发现更快直连时自动热切
                              </span>
                            </div>
                            <button
                              className={`fd-switch ${
                                wsConfig.auto_switch_better_route ? "on" : ""
                              }`}
                              onClick={() =>
                                toggleAutoSwitchBetterRoute(
                                  !wsConfig.auto_switch_better_route
                                )
                              }
                            />
                          </div>

                          <div className="fd-settings-item">
                            <div className="fd-settings-copy">
                              <span>仅点对点直连</span>
                              <span className="fd-settings-sub">
                                禁用中继转发
                              </span>
                            </div>
                            <button
                              className={`fd-switch ${wsConfig.direct_only ? "on" : ""}`}
                              onClick={() =>
                                patchWorkspaceToggle({
                                  direct_only: !wsConfig.direct_only,
                                })
                              }
                            />
                          </div>

                          {(hostStatus?.tailscale_detected ||
                            devices.some((d) =>
                              d.routes?.some((r) => r.kind === "tailscale")
                            )) && (
                            <div className="fd-settings-item">
                              <div className="fd-settings-copy">
                                <span>兼容 Tailscale</span>
                                <span className="fd-settings-sub">
                                  展示同组 Tailscale 节点
                                </span>
                              </div>
                              <button
                                className={`fd-switch ${
                                  wsConfig.enable_tailscale_fallback ? "on" : ""
                                }`}
                                onClick={() =>
                                  patchWorkspaceToggle({
                                    enable_tailscale_fallback:
                                      !wsConfig.enable_tailscale_fallback,
                                  })
                                }
                              />
                            </div>
                          )}
                        </div>
                      </div>

                      {hostStatus?.vpn_active === true && (
                        <div className="fd-settings-group">
                          <span className="fd-settings-group-title">代理绕行</span>
                          <div className="fd-settings-card">
                            <div className="fd-settings-item">
                              <div className="fd-settings-copy">
                                <span>已绕行代理 / VPN</span>
                                <span className="fd-settings-sub">
                                  经 {hostStatus.bound_physical_nic || "物理网卡"}
                                  {hostStatus.bound_physical_ip
                                    ? ` (${hostStatus.bound_physical_ip})`
                                    : ""}{" "}
                                  直连
                                </span>
                              </div>
                              <span className="fd-status-chip ok">已绕行</span>
                            </div>
                          </div>
                        </div>
                      )}

                      <details className="fd-advanced-details">
                        <summary>高级</summary>
                        <div className="fd-advanced-body">
                          <div className="fd-advanced-inline-row">
                            <div className="fd-settings-copy">
                              <span style={{ fontSize: 12.5 }}>Apollo 兼容模式</span>
                              <span className="fd-settings-sub">
                                仅排查兼容问题时回退旧内核
                              </span>
                            </div>
                            <button
                              className={`fd-switch ${wsConfig.use_apollo_fallback ? "on" : ""}`}
                              onClick={() =>
                                patchWorkspaceToggle({
                                  use_apollo_fallback: !wsConfig.use_apollo_fallback,
                                })
                              }
                            />
                          </div>

                          {!hostStatus?.vpn_active && (
                            <div className="fd-advanced-inline-row">
                              <div className="fd-settings-copy">
                                <span style={{ fontSize: 12.5 }}>物理网卡直连</span>
                                <span className="fd-settings-sub">
                                  {hostStatus?.bound_physical_nic || "默认网卡"}
                                  {hostStatus?.bound_physical_ip
                                    ? ` (${hostStatus.bound_physical_ip})`
                                    : ""}
                                </span>
                              </div>
                              <span className="fd-status-chip ok">直连</span>
                            </div>
                          )}

                          <div className="fd-route-divider" style={{ margin: "2px 0" }} />

                          <div style={{ display: "flex", flexDirection: "column", gap: 6 }}>
                            <div className="fd-strength-row">
                              <span className="fd-field-label">设备组主密钥</span>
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
                                style={{ flex: 1, minWidth: 0 }}
                                type={showPassphrase ? "text" : "password"}
                                value={wsConfig.passphrase}
                                onChange={(e) =>
                                  setWsConfig((c) => ({
                                    ...c,
                                    passphrase: e.target.value,
                                  }))
                                }
                              />
                              <button
                                className="fd-btn-sm"
                                onClick={() => setShowPassphrase((v) => !v)}
                              >
                                {showPassphrase ? "隐藏" : "显示"}
                              </button>
                              <button
                                className="fd-btn-sm"
                                onClick={async () => {
                                  const gen = await invoke<string>(
                                    "generate_workspace_passphrase"
                                  );
                                  setWsConfig((c) => ({ ...c, passphrase: gen }));
                                  setShowPassphrase(true);
                                }}
                              >
                                <KeyRound size={12} />
                                换新
                              </button>
                            </div>
                          </div>

                          <span className="fd-field-label">中继服务器地址</span>
                          <input
                            className="fd-input fd-mono"
                            value={wsConfig.relay_url}
                            onChange={(e) =>
                              setWsConfig((c) => ({ ...c, relay_url: e.target.value }))
                            }
                            placeholder="http://IP:3340 或 https://..."
                          />
                          <span className="fd-field-label">信令发现地址</span>
                          <input
                            className="fd-input fd-mono"
                            value={wsConfig.rendezvous_url}
                            onChange={(e) =>
                              setWsConfig((c) => ({
                                ...c,
                                rendezvous_url: e.target.value,
                              }))
                            }
                            placeholder="http://IP:3341 或 https://..."
                          />
                          <span className="fd-field-label">访问令牌（可选）</span>
                          <div style={{ display: "flex", gap: 6 }}>
                            <input
                              className="fd-input fd-mono"
                              style={{ flex: 1, minWidth: 0 }}
                              value={wsConfig.invite_code}
                              onChange={(e) =>
                                setWsConfig((c) => ({
                                  ...c,
                                  invite_code: e.target.value,
                                }))
                              }
                              placeholder="留空则不校验"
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
                                      ? `令牌有效 · 已用 ${mb} MB / ${res.quota_limit_gb} GB`
                                      : "令牌无效或已超额"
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
                            <span className="fd-settings-sub">{wsQuotaMsg}</span>
                          )}
                          <button
                            className="fd-btn-primary"
                            disabled={wsSaving}
                            onClick={() => saveWorkspace(wsConfig)}
                          >
                            {wsSaving ? "保存中..." : "保存高级设置"}
                          </button>
                        </div>
                      </details>

                      <div className="fd-settings-group">
                        <span className="fd-settings-group-title">关于</span>
                        <div className="fd-settings-card">
                          <div className="fd-settings-item">
                            <div className="fd-settings-copy">
                              <span>版本</span>
                              <span className="fd-mono fd-settings-sub">
                                FastDesk v{appVer?.version || "0.2.10"}
                              </span>
                            </div>
                            <button
                              className={
                                updateInfo?.update_available
                                  ? "fd-btn-primary"
                                  : "fd-btn-sm"
                              }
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
                        </div>
                      </div>
                    </>
                  )}
                </div>
              </>
            )}

            {renderedDrawer === "files" && currentDevice && (
              <>
                <div className="fd-drawer-header">
                  <span className="fd-drawer-title">
                    文件快传 · {getDeviceDisplayName(currentDevice)}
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
                    {uploadingFile
                      ? `正在上传 ${uploadingFile}...`
                      : "拖拽文件到此处或点击选择上传"}
                  </span>
                  <span style={{ fontSize: 11, color: "var(--text-3)" }}>
                    {uploadingFile
                      ? "请稍候，上传完成后将自动刷新目录"
                      : "将保存到当前打开的远端目录"}
                  </span>
                  <input
                    ref={fileInputRef}
                    type="file"
                    multiple
                    style={{ display: "none" }}
                    onChange={(e) => {
                      uploadBrowserFiles(e.target.files);
                      e.currentTarget.value = "";
                    }}
                  />
                </div>

                <div className="fd-list-col">
                  {filesLoading && (
                    <span style={{ fontSize: 12, color: "var(--text-3)" }}>
                      加载目录中...
                    </span>
                  )}
                  {!filesLoading && dirListing && dirListing.entries.length === 0 && (
                    <span
                      style={{
                        fontSize: 12,
                        color: "var(--text-3)",
                        padding: "12px 4px",
                        textAlign: "center",
                      }}
                    >
                      当前目录为空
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
                              flexShrink: 0,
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

            {renderedDrawer === "clipboard" && (
              <>
                <div className="fd-drawer-header">
                  <div style={{ display: "inline-flex", alignItems: "center", gap: 7 }}>
                    <span className="fd-drawer-title">剪贴板同步</span>
                    <span className="fd-clip-count fd-mono">{clipItems.length}</span>
                  </div>
                  <div className="fd-clip-head-actions">
                    {clipItems.length > 0 && (
                      <button
                        className="fd-btn-sm"
                        title="清空本次会话记录"
                        onClick={clearClipHistory}
                      >
                        <Trash2 size={12} />
                        <span>清空</span>
                      </button>
                    )}
                    <button className="fd-btn-sm" onClick={() => setDrawer(null)}>
                      <X size={13} />
                    </button>
                  </div>
                </div>

                <div className="fd-clip-status-bar">
                  <div className="fd-clip-status-left">
                    <span
                      className={`fd-clip-status-dot ${clipPaused ? "paused" : ""}`}
                    />
                    <span>{clipPaused ? "同步已暂停" : "双向自动同步已开启"}</span>
                  </div>
                  <div className="fd-clip-status-btns">
                    <button
                      className="fd-btn-sm"
                      disabled={clipSyncing}
                      onClick={syncClipboardNow}
                    >
                      <RefreshCw
                        size={11.5}
                        className={clipSyncing ? "fd-spin" : ""}
                      />
                      <span>立即同步</span>
                    </button>
                    <button className="fd-btn-sm" onClick={toggleClipPaused}>
                      {clipPaused ? <Play size={11.5} /> : <Pause size={11.5} />}
                      <span>{clipPaused ? "恢复" : "暂停"}</span>
                    </button>
                  </div>
                </div>

                <LiquidTabs
                  size="xs"
                  fullWidth
                  ariaLabel="剪贴板内容筛选"
                  activeId={clipFilter}
                  items={[
                    { id: "all", label: `全部 (${clipItems.length})` },
                    {
                      id: "text",
                      label: `文字 (${
                        clipItems.filter((i) => i.kind === "text").length
                      })`,
                    },
                    {
                      id: "image",
                      label: `图片 (${
                        clipItems.filter((i) => i.kind === "image").length
                      })`,
                    },
                  ]}
                  onSelect={(id) =>
                    setClipFilter(id as "all" | "text" | "image")
                  }
                />

                <div className="fd-clip-list">
                  {(() => {
                    const visibleItems = clipItems.filter((it) =>
                      clipFilter === "all" ? true : it.kind === clipFilter
                    );
                    if (visibleItems.length === 0) {
                      return (
                        <div className="fd-clip-empty">
                          <ClipboardList size={20} strokeWidth={1.6} />
                          <div>
                            {clipItems.length === 0
                              ? "暂无跨机剪贴板同步记录。远控期间复制文字或截图会自动记录在这里，也可以点击上方「立即同步」手动推送本机剪贴板。"
                              : "当前筛选条件下暂无记录。"}
                          </div>
                        </div>
                      );
                    }
                    return visibleItems.map((item) => {
                      const isInbound = item.direction === "remote->local";
                      const kindMeta =
                        item.kind === "image"
                          ? item.size_bytes
                            ? `图片 · ${formatBytes(item.size_bytes)}`
                            : "图片"
                          : item.char_count
                          ? `文字 · ${item.char_count} 字`
                          : "文字";
                      return (
                        <div key={item.id} className="fd-clip-card">
                          <div className="fd-clip-meta">
                            <div className="fd-clip-meta-left">
                              <span
                                className={`fd-clip-dir ${
                                  isInbound ? "inbound" : ""
                                }`}
                              >
                                {isInbound ? "远端 → 本机" : "本机 → 远端"}
                              </span>
                              <span className="fd-clip-kind fd-mono">
                                {kindMeta}
                              </span>
                            </div>
                            <span className="fd-clip-time fd-mono">
                              {formatClipTime(item.timestamp)}
                            </span>
                          </div>

                          {item.kind === "image" && item.thumbnail_data_url ? (
                            <div className="fd-clip-thumb-wrap">
                              <img
                                className="fd-clip-thumb"
                                src={item.thumbnail_data_url}
                                alt="剪贴板截图"
                              />
                            </div>
                          ) : (
                            <div className="fd-clip-text">{item.preview}</div>
                          )}

                          <div className="fd-clip-actions">
                            <button
                              type="button"
                              className="fd-clip-btn"
                              onClick={() => copyClipItem(item.sha256)}
                            >
                              <Copy size={11.5} />
                              <span>复制到本机</span>
                            </button>
                            <button
                              type="button"
                              className="fd-clip-btn accent"
                              onClick={() => resendClipItem(item.sha256)}
                            >
                              <Send size={11.5} />
                              <span>发到远端</span>
                            </button>
                          </div>
                        </div>
                      );
                    });
                  })()}
                </div>

                <div className="fd-clip-foot">
                  仅保存在本机内存（最多 24 条），退出应用自动清除
                </div>
              </>
            )}

            {renderedDrawer === "workspace" && (
              <>
                <div className="fd-drawer-header">
                  <span className="fd-drawer-title">添加与配对设备</span>
                  <button className="fd-btn-sm" onClick={() => setDrawer(null)}>
                    <X size={13} />
                  </button>
                </div>

                {wsQrSvg && (
                  <div className="fd-qr-box">
                    <div
                      className="fd-qr-svg"
                      dangerouslySetInnerHTML={{ __html: wsQrSvg }}
                    />
                    <div style={{ fontSize: 11.5, color: "var(--text-2)", textAlign: "center" }}>
                      扫码或复制连接码给另一台设备，自动端到端加密直连
                    </div>
                    <div style={{ display: "flex", gap: 6 }}>
                      <button
                        className="fd-btn-primary"
                        style={{ height: 30, fontSize: 12 }}
                        onClick={async () => {
                          await navigator.clipboard.writeText(wsQrUri);
                          showToast("已复制连接码");
                        }}
                      >
                        <Copy size={12} />
                        复制连接码
                      </button>
                      <button
                        className="fd-btn-sm"
                        onClick={() => renderWorkspaceQr()}
                      >
                        <QrCode size={12} />
                        刷新
                      </button>
                    </div>
                  </div>
                )}

                <div style={{ display: "flex", flexDirection: "column", gap: 6 }}>
                  <span className="fd-field-label">粘贴连接码加入</span>
                  <div style={{ display: "flex", gap: 6 }}>
                    <input
                      className="fd-input"
                      style={{ flex: 1, minWidth: 0 }}
                      value={wsImportText}
                      onChange={(e) => setWsImportText(e.target.value)}
                      onKeyDown={(e) => {
                        if (e.key === "Enter" && wsImportText.trim()) {
                          quickImportPairCode(wsImportText);
                        }
                      }}
                      placeholder="粘贴 fastdesk://... 连接码"
                    />
                    <button
                      className="fd-btn-primary"
                      style={{ height: 32, padding: "0 12px", fontSize: 12 }}
                      disabled={quickJoining || !wsImportText.trim()}
                      onClick={() => quickImportPairCode(wsImportText)}
                    >
                      {quickJoining ? "添加中..." : "添加"}
                    </button>
                  </div>
                </div>

                <div className="fd-host-card">
                  <div className="fd-setting-row">
                    <span>已配对设备</span>
                    <span className="fd-status-chip ok">
                      {wsConfig.known_peers.length} 台
                    </span>
                  </div>
                  <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
                    <button
                      className="fd-btn-sm"
                      onClick={() => openSettings("host")}
                    >
                      本机与权限
                    </button>
                    <button
                      className="fd-btn-sm"
                      onClick={() => openSettings("network")}
                    >
                      网络与中继
                    </button>
                  </div>
                </div>
              </>
            )}

            {renderedDrawer === "ports" && currentDevice && (
              <>
                <div className="fd-drawer-header">
                  <span className="fd-drawer-title">
                    端口映射 · {getDeviceDisplayName(currentDevice)}
                  </span>
                  <button className="fd-btn-sm" onClick={() => setDrawer(null)}>
                    <X size={13} />
                  </button>
                </div>

                <div
                  style={{
                    display: "grid",
                    gridTemplateColumns: "minmax(0, 1fr) minmax(0, 1fr) auto",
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
                    forwards.map((f) => {
                      const peerLabel =
                        devices.find((d) => d.ip === f.host_ip)?.name || f.host_ip;
                      return (
                        <div key={f.id} className="fd-file-row">
                          <span
                            className="fd-mono fd-file-name"
                            style={{ fontSize: 11.5, minWidth: 0, flex: 1 }}
                            title={`127.0.0.1:${f.local_port} → ${f.host_ip}:${f.remote_port}`}
                          >
                            :{f.local_port} → {peerLabel}:{f.remote_port}
                          </span>
                          <div style={{ display: "flex", gap: 6, flexShrink: 0 }}>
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
                      );
                    })
                  )}
                </div>
              </>
            )}

            {renderedDrawer === "update" && (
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
                      <FastDeskLogo size={42} />
                    </div>
                    <div style={{ display: "flex", flexDirection: "column", gap: 3, minWidth: 0 }}>
                      <div style={{ display: "flex", alignItems: "center", gap: 7, flexWrap: "wrap" }}>
                        <strong style={{ fontSize: 14 }}>FastDesk</strong>
                        <span className="fd-status-chip fd-mono">
                          v{appVer?.version || updateInfo?.current_version || "0.2.10"}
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
                      <span>正在检查最新版本...</span>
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
                    <div style={{ display: "flex", flexDirection: "column", gap: 6 }}>
                      <div className="fd-update-row">
                        <CheckCircle2 size={15} color="#10b981" />
                        <span style={{ fontWeight: 550 }}>
                          已是最新版本（v{updateInfo?.latest_version || appVer?.version || "0.2.10"}）
                        </span>
                      </div>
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

        {/* Delete Device Confirmation Modal */}
        {renderedDeleteTarget && (
          <div
            className={`fd-modal-mask ${deleteTarget ? "" : "closing"}`}
            onClick={() => !deletingDevice && setDeleteTarget(null)}
          >
            <div className="fd-modal" onClick={(e) => e.stopPropagation()}>
              <div
                style={{
                  display: "flex",
                  alignItems: "center",
                  justifyContent: "space-between",
                  gap: 8,
                }}
              >
                <strong style={{ fontSize: 14.5 }}>
                  删除设备「{getDeviceDisplayName(renderedDeleteTarget)}」？
                </strong>
                <button
                  className="fd-btn-sm"
                  disabled={deletingDevice}
                  onClick={() => setDeleteTarget(null)}
                >
                  <X size={13} />
                </button>
              </div>
              <div
                style={{
                  fontSize: 12.5,
                  color: "var(--text-2)",
                  lineHeight: 1.55,
                }}
              >
                将从设备列表中移除该设备，并清除其配对记录、连接偏好和证书信任指纹。之后可在「设备管理」中一键恢复显示或重新扫码配对。
              </div>
              <div
                className="fd-mono"
                style={{
                  fontSize: 11.5,
                  color: "var(--text-3)",
                  padding: "6px 10px",
                  borderRadius: 6,
                  background: "var(--bg-subtle)",
                }}
              >
                {renderedDeleteTarget.os === "macos"
                  ? "macOS"
                  : renderedDeleteTarget.os === "windows"
                  ? "Windows"
                  : renderedDeleteTarget.os}{" "}
                · {formatDeviceAddress(renderedDeleteTarget)}
              </div>
              <div
                style={{
                  display: "flex",
                  justifyContent: "flex-end",
                  gap: 8,
                  marginTop: 2,
                }}
              >
                <button
                  className="fd-btn-sm"
                  disabled={deletingDevice}
                  onClick={() => setDeleteTarget(null)}
                >
                  取消
                </button>
                <button
                  className="fd-btn-danger"
                  disabled={deletingDevice}
                  onClick={() => handleConfirmDeleteDevice(renderedDeleteTarget)}
                >
                  <Trash2 size={12.5} />
                  <span>{deletingDevice ? "删除中..." : "确认删除"}</span>
                </button>
              </div>
            </div>
          </div>
        )}

        {/* Fallback Pairing Modal (only if target host runs without Sidecar) */}
        {renderedPairModal && (
          <div className={`fd-modal-mask ${pairModal ? "" : "closing"}`}>
            <div className="fd-modal">
              <div style={{ display: "flex", justifyContent: "space-between" }}>
                <strong style={{ fontSize: 14 }}>
                  首次配对 {getDeviceDisplayName(renderedPairModal.dev)}
                </strong>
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
                请在被控电脑上确认以下 4 位安全配对码以完成首次授权：
              </div>
              <div className="fd-pin-code fd-mono">{renderedPairModal.pin}</div>
              {renderedPairModal.webUrl ? (
                <button
                  className="fd-btn-sm"
                  style={{ justifyContent: "center" }}
                  onClick={() =>
                    invoke("open_external_url", { url: renderedPairModal.webUrl }).catch(() => {})
                  }
                >
                  <ExternalLink size={12} />
                  <span>打开远端配对页 ({renderedPairModal.webUrl})</span>
                </button>
              ) : (
                <div style={{ fontSize: 11.5, color: "var(--text-3)", lineHeight: 1.5 }}>
                  提示：在对方电脑复制「本机连接码」并粘贴加入同一工作区，即可自动免密配对，无需手动输入配对码。
                </div>
              )}
              <div style={{ fontSize: 11.5, color: "var(--text-3)" }}>
                {renderedPairModal.status}
              </div>
            </div>
          </div>
        )}

        {renderedToast && (
          <div
            className={`fd-toast ${toast ? "" : "leaving"}`}
            title="点击关闭提示"
            onClick={() => setToast("")}
          >
            {renderedToast}
          </div>
        )}
      </main>
    </div>
  );
}
