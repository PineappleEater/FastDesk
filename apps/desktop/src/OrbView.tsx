import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import HelpTip from "./components/HelpTip";
import { listen } from "@tauri-apps/api/event";
import {
  Shield,
  Mic,
  MicOff,
  Pin,
  AudioLines,
  Bot,
  Pause,
  Play,
  Cloud,
  Laptop,
  ShieldCheck,
  Eye,
  Monitor,
  MonitorSpeaker,
  X,
  Volume2,
  VolumeX,
  SlidersHorizontal,
  ChevronRight,
  ChevronDown,
  Image,
  Contrast,
  AppWindow,
  Gamepad2,
  Wrench,
  Maximize2,
  Minimize2,
  LogOut,
  Check,
  Camera,
  Lock,
  KeyRound,
  Network,
  RefreshCw,
  Zap,
  Power,
} from "lucide-react";
import type {
  AgentStatus,
  BetterRouteEvent,
  DisplayMode,
  KeymapMode,
  MouseMode,
  RouteCandidate,
  RouteKind,
  RouteSwitchedEvent,
  ScaleMode,
  StreamHealthEvent,
  StreamTelemetry,
  WorkspaceConfig,
} from "./types";
import { useOrbGlass } from "./useOrbGlass";
import LiquidTabs from "./components/LiquidTabs";
import DisplaySwitcher from "./components/DisplaySwitcher";
import { normalizeRelayUrl, useI18n } from "./i18n";
import {
  DISPLAY_FILTERS,
  FILTER_SCOPE,
  FILTER_STRENGTH_STOPS,
  HUD_OPACITY_STOPS,
  getDisplayFilterPreset,
  normalizeFilterMode,
  pushDisplayFilter,
  readDisplayFilter,
  snapFilterStrength,
  snapHudOpacity,
} from "./displayFilter";

const NO_AGENT: AgentStatus = { available: false, allowed: false, activity: "idle" };

type SubmenuKey =
  | null
  | "network"
  | "screen"
  | "quality"
  | "filter"
  | "window"
  | "audio"
  | "security"
  | "peripheral"
  | "tools";

type TopbarTipState = {
  label: string;
  sub?: string;
  left?: number;
  right?: number;
  top: number;
  centered?: boolean;
};

const SUBMENU_HEIGHT: Record<Exclude<SubmenuKey, null>, number> = {
  network: 528,
  screen: 452,
  quality: 336,
  filter: 392,
  window: 320,
  audio: 148,
  security: 148,
  peripheral: 248,
  tools: 244,
};

function usesVirtualDisplay(mode: DisplayMode): boolean {
  return mode === "super_screen" || mode === "virtual_extended";
}

function hidesPhysicalDisplays(mode: DisplayMode): boolean {
  return mode === "super_screen" || mode === "physical_privacy";
}

type VoiceState = {
  visible: boolean;
  controls?: boolean;
  cloud?: boolean;
  message: string;
  prompt: "" | "type" | "send";
  full: boolean;
  direct: boolean;
  failed?: boolean;
};

function displayModeLabel(mode: DisplayMode, isEn = false): string {
  switch (mode) {
    case "super_screen":
      return isEn ? "Virtual" : "虚拟屏";
    case "virtual_extended":
      return isEn ? "Extended" : "虚拟扩展屏";
    case "physical":
    case "physical_privacy":
      return isEn ? "Physical" : "物理屏";
  }
}

function formatDuration(totalSecs: number): string {
  const h = Math.floor(totalSecs / 3600);
  const m = Math.floor((totalSecs % 3600) / 60);
  const s = totalSecs % 60;
  return [h, m, s].map((v) => String(v).padStart(2, "0")).join(":");
}

function SignalBarsIcon({ relay = false }: { relay?: boolean }) {
  return (
    <svg
      width="13"
      height="11"
      viewBox="0 0 14 12"
      fill={relay ? "var(--amber)" : "var(--green)"}
    >
      <rect x="1" y="8" width="2.2" height="3.5" rx="0.8" />
      <rect x="4.5" y="5.8" width="2.2" height="5.7" rx="0.8" />
      <rect x="8" y="3.5" width="2.2" height="8" rx="0.8" opacity={relay ? 0.35 : 1} />
      <rect x="11.5" y="1" width="2.2" height="10.5" rx="0.8" opacity={relay ? 0.25 : 1} />
    </svg>
  );
}

export default function OrbView() {
  const { isEn, tr, loc } = useI18n();
  const [menuOpen, setMenuOpen] = useState(false);
  const [voicePicker, setVoicePicker] = useState(false);
  const [agentPicker, setAgentPicker] = useState(false);
  const [agent, setAgent] = useState<AgentStatus>(NO_AGENT);
  const sharing = useRef(false);
  sharing.current = agent.activity !== "idle";
  const [pasteLongText, setPasteLongText] = useState(false);
  const [submenu, setSubmenu] = useState<SubmenuKey>(null);
  const [submenuTop, setSubmenuTop] = useState(0);
  const [submenuSide, setSubmenuSide] = useState<"left" | "right">("left");
  const [fsMenuRight, setFsMenuRight] = useState<number | null>(null);
  const [tel, setTel] = useState<StreamTelemetry | null>(null);
  const [isFsInstant, setIsFsInstant] = useState<boolean | null>(null);
  const [fsBarVisible, setFsBarVisible] = useState(true);
  const [fsDisplayPickerActive, setFsDisplayPickerActive] = useState(false);
  const [notice, setNotice] = useState("");
  const [reconfiguring, setReconfiguring] = useState(false);
  const [localSwitchingDisplayId, setLocalSwitchingDisplayId] = useState<string | null>(null);
  const [nativeSwitchingDisplayId, setNativeSwitchingDisplayId] = useState<string | null>(null);
  const switchingDisplayId = localSwitchingDisplayId ?? nativeSwitchingDisplayId;
  const [wsAliases, setWsAliases] = useState<Record<string, string>>({});
  const [wsKnownPeers, setWsKnownPeers] = useState<
    Array<{ endpoint_id: string; name: string }>
  >([]);
  const [openingAuxId, setOpeningAuxId] = useState<string | null>(null);
  const [togglingDisplayId, setTogglingDisplayId] = useState<string | null>(null);
  const [moreModesOpen, setMoreModesOpen] = useState(false);
  const [proCodecOpen, setProCodecOpen] = useState(false);
  const [shieldLockedPulse, setShieldLockedPulse] = useState(false);

  const [displayMode, setDisplayMode] = useState<DisplayMode>("super_screen");
  const [resKey, setResKey] = useState<string>("2560x1600");
  const [dpiPct, setDpiPct] = useState<number>(150);
  const [dpiAvailable, setDpiAvailable] = useState<number[]>([
    100, 125, 150, 175, 200,
  ]);
  const [fps, setFps] = useState<number>(120);
  const [bitrateKbps, setBitrateKbps] = useState<number>(0);
  const [chroma444, setChroma444] = useState(true);
  const [virtualDisplay, setVirtualDisplay] = useState(true);
  const [preferredCodec, setPreferredCodec] = useState<string>("auto");
  const [chromaProfile, setChromaProfile] = useState<string>("auto");
  const [colorFullRange, setColorFullRange] = useState<boolean>(true);
  const [fecGroupSize, setFecGroupSize] = useState<number>(4);
  const [vfrEnabled, setVfrEnabled] = useState<boolean>(false);

  const [scaleMode, setScaleMode] = useState<ScaleMode>("fit");
  const [fsPinTopbar, setFsPinTopbar] = useState(false);
  const [alwaysOnTop, setAlwaysOnTop] = useState(false);
  const [miniMode, setMiniMode] = useState(false);
  const [showHud, setShowHud] = useState<boolean>(() => {
    try {
      return localStorage.getItem("fastdesk_show_hud") !== "false";
    } catch {
      return true;
    }
  });
  const [hudOpacity, setHudOpacity] = useState<number>(() => {
    try {
      const raw = localStorage.getItem("fastdesk_hud_opacity");
      if (raw !== null) return snapHudOpacity(raw);
    } catch {}
    return 80;
  });
  const initFilter = readDisplayFilter();
  const [filterMode, setFilterMode] = useState<number>(initFilter.mode);
  const [filterStrength, setFilterStrength] = useState<number>(initFilter.strength);

  const [muted, setMuted] = useState(false);
  const [hostMuted, setHostMuted] = useState(false);
  const [hoveredTip, setHoveredTip] = useState<TopbarTipState | null>(null);
  const [privacyScreen, setPrivacyScreen] = useState(true);
  const [autoLock, setAutoLock] = useState(false);
  const [readOnly, setReadOnly] = useState(false);

  const [mouseMode, setMouseMode] = useState<MouseMode>("free_absolute");
  const [keymapMode, setKeymapMode] = useState<KeymapMode>("office_smart");
  const [hideLocalCursor, setHideLocalCursor] = useState<boolean>(() => {
    try {
      return localStorage.getItem("fastdesk_hide_local_cursor") !== "false";
    } catch {
      return true;
    }
  });
  const [screenPx, setScreenPx] = useState<[number, number]>([2560, 1600]);
  const [isMacClient, setIsMacClient] = useState(() => !/Windows/i.test(navigator.userAgent));

  // Live multi-route state & better-route upgrade prompt
  const [sessionRoutes, setSessionRoutes] = useState<RouteCandidate[]>([]);
  const [activeRouteKind, setActiveRouteKind] = useState<string>("");
  const [activeRelayUrl, setActiveRelayUrl] = useState<string>("");
  const [autoSwitchBetter, setAutoSwitchBetter] = useState(false);
  const [savingAutoSwitch, setSavingAutoSwitch] = useState(false);
  const [probingRoutes, setProbingRoutes] = useState(false);
  const [switchingRoute, setSwitchingRoute] = useState<string | null>(null);
  const [betterRouteOffer, setBetterRouteOffer] = useState<BetterRouteEvent | null>(
    null
  );
  const [streamHealth, setStreamHealth] = useState<StreamHealthEvent>({
    status: "connected",
    attempt: 0,
    max_attempts: 20,
    message: "",
  });
  const streamHealthStatusRef = useRef<StreamHealthEvent["status"]>("connected");

  const dragOrigin = useRef<{ x: number; y: number } | null>(null);
  const topbarRef = useRef<HTMLDivElement | null>(null);
  const fsCapsuleHoveredRef = useRef(false);
  const [voice, setVoice] = useState<VoiceState | null>(null);
  const listening = useRef(false);
  listening.current = !!voice;
  const fsDisplayPickerActiveRef = useRef(false);
  const localDisplaySwitchRef = useRef<{ displayId: string } | null>(null);
  const nativeDisplaySwitchRef = useRef<string | null>(null);
  const telemetryPollRef = useRef(0);
  const acceptedTelemetryPollRef = useRef(0);
  const menuRef = useRef<HTMLDivElement | null>(null);
  const dpiFetched = useRef(false);
  const menuOpenRef = useRef(false);
  const hoverTimerRef = useRef<number | null>(null);
  const tipHideTimerRef = useRef<number | null>(null);
  const betterOfferRef = useRef<BetterRouteEvent | null>(null);
  const dismissedOffers = useRef<Set<string>>(new Set());
  const showHudRef = useRef(showHud);
  const hudOpacityRef = useRef(hudOpacity);
  const filterModeRef = useRef(filterMode);
  const filterStrengthRef = useRef(filterStrength);
  const hideLocalCursorRef = useRef(hideLocalCursor);
  const lastOrbStateEventTsRef = useRef(0);
  const pendingMutationsRef = useRef<Record<string, number>>({});

  betterOfferRef.current = betterRouteOffer;
  showHudRef.current = showHud;
  hudOpacityRef.current = hudOpacity;
  filterModeRef.current = filterMode;
  filterStrengthRef.current = filterStrength;
  hideLocalCursorRef.current = hideLocalCursor;

  function markPending(group: string, ttlMs = 1000) {
    pendingMutationsRef.current[group] = Date.now() + ttlMs;
  }

  function clearPending(group: string) {
    pendingMutationsRef.current[group] = 0;
  }

  function isPending(group: string): boolean {
    return (pendingMutationsRef.current[group] ?? 0) > Date.now();
  }

  const syncFsTopbarHover = useCallback((activate = false) => {
    const hovered = streamHealthStatusRef.current !== "connected" || sharing.current || listening.current || fsCapsuleHoveredRef.current || fsDisplayPickerActiveRef.current;
    if (hovered) {
      if (activate) {
        invoke("set_topbar_hover", { hovered: true }).catch(() => {});
      }
      return;
    }
    invoke("set_topbar_hover", { hovered: false }).catch(() => {});
  }, []);

  // In full screen, keep the bar down while the picture is frozen.
  useEffect(() => {
    syncFsTopbarHover(true);
  }, [streamHealth.status, syncFsTopbarHover]);

  const setDisplayPickerActive = useCallback(
    (active: boolean) => {
      if (fsDisplayPickerActiveRef.current === active) return;
      fsDisplayPickerActiveRef.current = active;
      setFsDisplayPickerActive(active);
      syncFsTopbarHover(active);
    },
    [syncFsTopbarHover]
  );

  useEffect(() => {
    if (displayMode === "virtual_extended") {
      setMoreModesOpen(true);
    }
  }, [displayMode]);

  function showTopbarTip(el: HTMLElement | null, label: string, sub?: string) {
    if (tipHideTimerRef.current) {
      window.clearTimeout(tipHideTimerRef.current);
      tipHideTimerRef.current = null;
    }
    if (!el || menuOpenRef.current) {
      setHoveredTip(null);
      return;
    }
    const r = el.getBoundingClientRect();
    const vw = window.innerWidth || 1200;
    const top = Math.round(r.bottom + 4);
    if (r.right > vw - 220) {
      setHoveredTip({
        label,
        sub,
        right: Math.max(8, Math.round(vw - r.right)),
        top,
        centered: false,
      });
    } else if (r.left < 160) {
      setHoveredTip({
        label,
        sub,
        left: Math.max(8, Math.round(r.left)),
        top,
        centered: false,
      });
    } else {
      setHoveredTip({
        label,
        sub,
        left: Math.max(12, Math.round(r.left + r.width / 2)),
        top,
        centered: true,
      });
    }
  }

  function hideTopbarTip(immediate = false) {
    if (tipHideTimerRef.current) {
      window.clearTimeout(tipHideTimerRef.current);
      tipHideTimerRef.current = null;
    }
    if (immediate) {
      setHoveredTip(null);
      return;
    }
    tipHideTimerRef.current = window.setTimeout(() => {
      tipHideTimerRef.current = null;
      setHoveredTip(null);
    }, 60);
  }

  // A click can dismiss a tip and open a menu in the same render. Give the
  // native child window one size per commit, with the menu taking priority.
  const overlayHeight = menuOpen ? (voicePicker || agentPicker ? 252 : 620) : betterRouteOffer ? 136 : hoveredTip ? 84 : 38;
  useLayoutEffect(() => {
    void invoke("set_orb_expanded", {
      expanded: overlayHeight > 38, width: 0, height: overlayHeight,
    }).catch(() => {});
  }, [overlayHeight]);

  async function refreshSessionRoutes(forceProbe = false) {
    if (probingRoutes && forceProbe) return;
    setProbingRoutes(true);
    try {
      const res = await invoke<{
        active_route_kind: string;
        active_relay_url?: string | null;
        auto_switch_better_route: boolean;
        routes: RouteCandidate[];
      }>("get_active_session_routes", { refresh: forceProbe });
      if (res) {
        setSessionRoutes(res.routes || []);
        setActiveRouteKind(res.active_route_kind || "");
        setActiveRelayUrl(normalizeRelayUrl(res.active_relay_url));
        if (!isPending("route")) setAutoSwitchBetter(Boolean(res.auto_switch_better_route));
      }
    } catch {
      // ignore if session inactive
    } finally {
      setProbingRoutes(false);
    }
  }

  async function handleSwitchRoute(
    kind: RouteKind,
    label?: string,
    relayUrl?: string | null,
    routeId?: string
  ) {
    if (switchingRoute || reconfiguring) return;
    markPending("route", 2500);
    setSwitchingRoute(routeId || kind);
    betterOfferRef.current = null;
    setBetterRouteOffer(null);
    syncFsTopbarHover();
    flashNotice(tr(`正在切换到 ${loc(label || kind)}…`, `Switching to ${loc(label || kind)}…`));
    try {
      const res = await invoke<{
        route_label: string;
        relay_url?: string | null;
        rtt_ms: number | null;
        bitrate_kbps?: number;
        seamless?: boolean;
      }>("switch_active_route", { routeKind: kind, relayUrl: relayUrl ?? null });
      setActiveRouteKind(kind);
      setActiveRelayUrl(kind === "p2p_relay" ? normalizeRelayUrl(res?.relay_url ?? relayUrl) : "");
      markPending("route", 1000);
      const rttTxt = res?.rtt_ms != null ? ` (${res.rtt_ms} ms)` : "";
      const mbpsTxt =
        res?.bitrate_kbps && res.bitrate_kbps > 0
          ? ` · ${Math.round(res.bitrate_kbps / 1000)}M`
          : "";
      const rl = loc(res?.route_label || label || kind);
      flashNotice(
        res?.seamless
          ? tr(`已切换到 ${rl}${rttTxt}`, `Switched to ${rl}${rttTxt}`)
          : tr(`已切换到 ${rl}${rttTxt}${mbpsTxt}`, `Switched to ${rl}${rttTxt}${mbpsTxt}`)
      );
      refreshSessionRoutes(false);
    } catch (e) {
      const msg = String(e);
      if (msg.includes("当前已在使用该链路")) {
        setActiveRouteKind(kind);
        setActiveRelayUrl(kind === "p2p_relay" ? normalizeRelayUrl(relayUrl) : "");
        flashNotice(tr(`当前已处于 ${loc(label || kind)}`, `Already on ${loc(label || kind)}`));
        refreshSessionRoutes(false);
      } else {
        flashNotice(tr(`切换失败，继续使用原线路：${msg}`, `Switch failed (kept current): ${msg}`));
      }
    } finally {
      setSwitchingRoute(null);
    }
  }

  async function handleToggleAutoSwitch(enabled: boolean, switchOfferNow?: BetterRouteEvent) {
    if (savingAutoSwitch || switchingRoute) return;
    setSavingAutoSwitch(true);
    markPending("route", 1000);
    setAutoSwitchBetter(enabled);
    try {
      await invoke("set_auto_switch_better_route", { enabled });
      if (enabled && switchOfferNow) {
        await handleSwitchRoute(switchOfferNow.route_kind, switchOfferNow.route_label);
      } else {
        flashNotice(
          enabled ? tr("已开启自动切换", "Auto-switch on") : tr("已关闭自动切换", "Auto-switch off")
        );
      }
    } catch (e) {
      clearPending("route");
      setAutoSwitchBetter(!enabled);
      flashNotice(tr(`设置失败: ${String(e)}`, `Update failed: ${String(e)}`));
    } finally {
      setSavingAutoSwitch(false);
    }
  }

  function dismissBetterRouteOffer() {
    if (betterRouteOffer) {
      dismissedOffers.current.add(betterRouteOffer.route_kind);
    }
    betterOfferRef.current = null;
    setBetterRouteOffer(null);
    syncFsTopbarHover();
  }

  function resolveOrbHostName(rawName?: string | null): string {
    const raw = (rawName || "").trim();
    if (!raw) return "LAPTOP";
    const norm = raw.toLowerCase();
    const known = wsKnownPeers.find((k) => k.name.trim().toLowerCase() === norm);
    const epKey = known?.endpoint_id?.trim().toLowerCase();
    const alias =
      (epKey ? wsAliases[epKey] : undefined) || wsAliases[norm] || "";
    return alias.trim() || raw;
  }

  function flashNotice(msg: string) {
    setNotice(msg);
    setTimeout(() => setNotice((cur) => (cur === msg ? "" : cur)), 2200);
  }

  async function refreshRemoteDpi() {
    try {
      const res = await invoke<{
        ok: boolean;
        percent: number;
        available: number[];
      }>("get_remote_display_scale");
      if (res?.ok && res.percent > 0) {
        setDpiPct(res.percent);
        if (Array.isArray(res.available) && res.available.length > 0) {
          setDpiAvailable(res.available.filter((v) => v >= 100 && v <= 200).slice(0, 5));
        }
      }
    } catch {
      // ignore if sidecar absent
    }
  }

  useEffect(() => {
    invoke<[number, number]>("get_screen_resolution")
      .then((px) => {
        if (Array.isArray(px) && px.length === 2 && px[0] > 0 && px[1] > 0) {
          setScreenPx(px);
        }
      })
      .catch(() => {});
    invoke<string>("local_os")
      .then((os) => setIsMacClient(os === "macos"))
      .catch(() => {});
    invoke("set_display_filter", {
      mode: filterModeRef.current,
      strength: filterStrengthRef.current / 100,
    }).catch(() => {});

    const syncAliasesFromConfig = () => {
      invoke<WorkspaceConfig>("get_workspace_config")
        .then((cfg) => {
          setWsAliases(cfg?.peer_aliases ?? {});
          setWsKnownPeers(
            (cfg?.known_peers ?? []).map((k) => ({
              endpoint_id: k.endpoint_id,
              name: k.name,
            }))
          );
        })
        .catch(() => {});
    };
    syncAliasesFromConfig();

    const t = setInterval(async () => {
      const poll = ++telemetryPollRef.current;
      try {
        const res = await invoke<StreamTelemetry>("get_stream_telemetry");
        if (poll <= acceptedTelemetryPollRef.current) return;
        acceptedTelemetryPollRef.current = poll;
        if (res.active && (localDisplaySwitchRef.current || nativeDisplaySwitchRef.current)) {
          setTel((cur) => cur?.active ? { ...res, active_display_id: cur.active_display_id } : res);
        } else {
          setTel(res);
        }
        if (res.active) {
          if (Date.now() - lastOrbStateEventTsRef.current > 800) {
            setIsFsInstant(Boolean(res.is_fullscreen));
          }
          const effMode: DisplayMode =
            res.display_mode === "super_screen" ||
            res.display_mode === "virtual_extended" ||
            res.display_mode === "physical" ||
            res.display_mode === "physical_privacy"
              ? res.display_mode
              : !res.virtual_display
              ? res.privacy_screen
                ? "physical_privacy"
                : "physical"
              : res.privacy_screen
              ? "super_screen"
              : "virtual_extended";
          if (!isPending("display")) {
            setDisplayMode(effMode);
            setPrivacyScreen(res.privacy_screen);
            setVirtualDisplay(res.virtual_display);
            if (res.target_fps > 0) setFps(res.target_fps);
          }
          if (!isPending("window")) {
            setAlwaysOnTop(res.always_on_top);
            setMiniMode(res.mini_mode);
            setReadOnly(res.read_only);
            setFsPinTopbar(res.fs_pin_topbar);
            if (typeof res.auto_lock_on_disconnect === "boolean") {
              setAutoLock(res.auto_lock_on_disconnect);
            }
            if (
              res.scale_mode === "fit" ||
              res.scale_mode === "actual" ||
              res.scale_mode === "fill"
            ) {
              setScaleMode(res.scale_mode);
            }
          }
          if (!isPending("audio") && typeof res.audio_muted === "boolean") {
            setMuted(res.audio_muted);
          }
          if (!isPending("hostAudio") && typeof res.host_muted === "boolean") {
            setHostMuted(res.host_muted);
          }
          if (!isPending("cursor") && typeof res.hide_local_cursor === "boolean") {
            setHideLocalCursor(res.hide_local_cursor);
          }
          if (!isPending("route")) {
            if (res.active_route_kind) setActiveRouteKind(res.active_route_kind);
            if (typeof res.auto_switch_better_route === "boolean") {
              setAutoSwitchBetter(res.auto_switch_better_route);
            }
          }
          if (!isPending("proCodec")) {
            if (typeof res.preferred_codec === "string" && res.preferred_codec) {
              setPreferredCodec(res.preferred_codec);
            }
            if (typeof res.chroma_profile === "string" && res.chroma_profile) {
              setChromaProfile(res.chroma_profile);
            }
            if (typeof res.color_full_range === "boolean") {
              setColorFullRange(res.color_full_range);
            }
            if (typeof res.fec_group_size === "number") {
              setFecGroupSize(res.fec_group_size);
            }
            if (typeof res.vfr_enabled === "boolean") {
              setVfrEnabled(res.vfr_enabled);
            }
          }
          if (!dpiFetched.current) {
            dpiFetched.current = true;
            // Hydrate initial session preferences from Console launch config
            const initChroma = res.chroma.includes("4:4:4");
            setChroma444(initChroma);
            if (res.width > 0 && res.height > 0) {
              const candidate = `${res.width}x${res.height}`;
              const known = ["3840x2160", "2560x1600", "2560x1440", "1920x1200", "1920x1080"];
              setResKey(known.includes(candidate) ? candidate : "match");
            }
            if (typeof res.configured_bitrate_kbps === "number") {
              setBitrateKbps(res.configured_bitrate_kbps);
            } else if (typeof res.target_bitrate_kbps === "number" && res.target_bitrate_kbps > 0) {
              setBitrateKbps(res.target_bitrate_kbps);
            }
            const initMouse: MouseMode = res.mouse_mode.toLowerCase().includes("locked")
              ? "locked_relative"
              : "free_absolute";
            const initKeymap: KeymapMode = res.keymap_mode.toLowerCase().includes("passthrough")
              ? "passthrough"
              : "office_smart";
            setMouseMode(initMouse);
            setKeymapMode(initKeymap);
            if (!res.host_os || res.host_os === "windows") {
              refreshRemoteDpi();
            }
            refreshSessionRoutes(false);
            invoke("set_hud_prefs", {
              showHud: showHudRef.current,
              opacity: hudOpacityRef.current / 100,
            }).catch(() => {});
            invoke("set_display_filter", {
              mode: filterModeRef.current,
              strength: filterStrengthRef.current / 100,
            }).catch(() => {});
            // Sync persisted hide_local_cursor preference if user disabled it locally
            if (hideLocalCursorRef.current === false && res.hide_local_cursor !== false) {
              markPending("cursor", 1200);
              invoke("update_stream_options", {
                keymapMode: initKeymap,
                mouseMode: initMouse,
                privacyScreen: res.privacy_screen,
                virtualDisplay: res.virtual_display,
                chroma444: initChroma,
                showHud: showHudRef.current,
                audioMuted: Boolean(res.audio_muted),
                hideLocalCursor: false,
              }).catch(() => {});
            }
          }
        } else {
          if (dpiFetched.current || menuOpenRef.current || betterOfferRef.current) {
            dpiFetched.current = false;
            dismissedOffers.current.clear();
            pendingMutationsRef.current = {};
            setControlCenter(false);
            hideTopbarTip(true);
            betterOfferRef.current = null;
            setProCodecOpen(false);
            setPreferredCodec("auto");
            setChromaProfile("auto");
            setColorFullRange(true);
            setFecGroupSize(4);
            setVfrEnabled(false);
            setIsFsInstant(null);
            setFsBarVisible(true);
            fsCapsuleHoveredRef.current = false;
            fsDisplayPickerActiveRef.current = false;
            setFsDisplayPickerActive(false);
            setBetterRouteOffer(null);
            setSwitchingRoute(null);
            localDisplaySwitchRef.current = null;
            nativeDisplaySwitchRef.current = null;
            setLocalSwitchingDisplayId(null);
            setNativeSwitchingDisplayId(null);
            setReconfiguring(false);
            setProbingRoutes(false);
            setResKey("2560x1600");
            setBitrateKbps(0);
            setDpiPct(125);
            setDpiAvailable([100, 125, 150, 175, 200]);
            setNotice("");
            setSessionRoutes([]);
            setActiveRouteKind("");
            setActiveRelayUrl("");
            streamHealthStatusRef.current = "connected";
            setStreamHealth({
              status: "connected",
              attempt: 0,
              max_attempts: 20,
              message: "",
            });
            syncFsTopbarHover();
          }
        }
      } catch {
        // ignore
      }
    }, 250);

    let unlistenBetter: (() => void) | null = null;
    listen<BetterRouteEvent>("fastdesk-better-route-available", (ev) => {
      const offer = ev.payload;
      if (!offer || dismissedOffers.current.has(offer.route_kind)) return;
      setBetterRouteOffer(offer);
    })
      .then((fn) => {
        unlistenBetter = fn;
      })
      .catch(() => {});

    let unlistenSwitched: (() => void) | null = null;
    listen<RouteSwitchedEvent>("fastdesk-route-switched", (ev) => {
      const info = ev.payload;
      if (!info) return;
      betterOfferRef.current = null;
      setBetterRouteOffer(null);
      syncFsTopbarHover();
      setActiveRouteKind(info.route_kind);
      setActiveRelayUrl(
        info.route_kind === "p2p_relay" ? normalizeRelayUrl(info.relay_url) : ""
      );
      if (info.bitrate_kbps && info.bitrate_kbps > 0) {
        setBitrateKbps(info.bitrate_kbps);
      }
      if (info.auto_triggered) {
        const rttTxt = info.rtt_ms != null ? ` (${info.rtt_ms} ms)` : "";
        const rl = loc(info.route_label);
        flashNotice(
          info.seamless
            ? tr(`已切换到更快的线路：${rl}${rttTxt}`, `Switched to a faster route: ${rl}${rttTxt}`)
            : tr(`已自动切换至 ${rl}${rttTxt}`, `Switched route to ${rl}${rttTxt}`)
        );
      }
      refreshSessionRoutes(false);
    })
      .then((fn) => {
        unlistenSwitched = fn;
      })
      .catch(() => {});

    let unlistenAuto: (() => void) | null = null;
    listen<boolean>("fastdesk-auto-switch-changed", (ev) => {
      setAutoSwitchBetter(Boolean(ev.payload));
    })
      .then((fn) => {
        unlistenAuto = fn;
      })
      .catch(() => {});

    const dismissMenu = listen("fastdesk-dismiss-menu", () => {
      if (menuOpenRef.current) setControlCenter(false);
    });

    let unlistenOrbState: (() => void) | null = null;
    listen<{ is_fullscreen: boolean; visible: boolean }>(
      "fastdesk-orb-state",
      (ev) => {
        const p = ev.payload;
        if (!p) return;
        lastOrbStateEventTsRef.current = Date.now();
        const fs = Boolean(p.is_fullscreen);
        setIsFsInstant(fs);
        setFsBarVisible(fs ? Boolean(p.visible) : true);
        window.dispatchEvent(new Event("fastdesk-orb-layout"));
      }
    )
      .then((fn) => {
        unlistenOrbState = fn;
      })
      .catch(() => {});

    let unlistenUnlockStatus: (() => void) | null = null;
    listen<{ phase?: string; ok: boolean; message: string }>(
      "fastdesk-unlock-status",
      (ev) => {
        const p = ev.payload;
        if (!p) return;
        if (p.phase === "unlocking") {
          flashNotice(tr("正在自动解锁...", "Unlocking..."));
        } else if (!p.ok) {
          flashNotice(tr("自动解锁未成功，请手动输入或核对密码", "Auto-unlock failed; check password"));
        } else {
          setNotice("");
        }
      }
    )
      .then((fn) => {
        unlistenUnlockStatus = fn;
      })
      .catch(() => {});

    let unlistenAliases: (() => void) | null = null;
    listen("fastdesk-aliases-changed", () => {
      syncAliasesFromConfig();
    })
      .then((fn) => {
        unlistenAliases = fn;
      })
      .catch(() => {});

    let unlistenHealth: (() => void) | null = null;
    listen<StreamHealthEvent>("fastdesk-stream-health", (ev) => {
      const p = ev.payload;
      if (!p) return;
      const prev = streamHealthStatusRef.current;
      streamHealthStatusRef.current = p.status;
      setStreamHealth(p);
      if (p.status === "connected" && prev !== "connected") {
        flashNotice(tr("已自动恢复连接", "Connection restored"));
        refreshSessionRoutes(false);
      }
    })
      .then((fn) => {
        unlistenHealth = fn;
      })
      .catch(() => {});

    let unlistenDisplayFilter: (() => void) | null = null;
    listen<{ mode: number; strength: number }>("fastdesk-display-filter-changed", (ev) => {
      const p = ev.payload;
      if (!p) return;
      const cleanMode = normalizeFilterMode(p.mode);
      const cleanStrength = snapFilterStrength(p.strength);
      setFilterMode(cleanMode);
      setFilterStrength(cleanStrength);
      filterModeRef.current = cleanMode;
      filterStrengthRef.current = cleanStrength;
    })
      .then((fn) => {
        unlistenDisplayFilter = fn;
      })
      .catch(() => {});

    return () => {
      clearInterval(t);
      if (hoverTimerRef.current) {
        window.clearTimeout(hoverTimerRef.current);
        hoverTimerRef.current = null;
      }
      if (unlistenBetter) unlistenBetter();
      if (unlistenSwitched) unlistenSwitched();
      if (unlistenAuto) unlistenAuto();
      void dismissMenu.then((off) => off()).catch(() => {});
      if (unlistenOrbState) unlistenOrbState();
      if (unlistenUnlockStatus) unlistenUnlockStatus();
      if (unlistenAliases) unlistenAliases();
      if (unlistenHealth) unlistenHealth();
      if (unlistenDisplayFilter) unlistenDisplayFilter();
    };
  }, []);

  // Keep Orb menu state synchronized when native window enters/exits fullscreen
  useEffect(() => {
    if (!tel?.active) return;
    if (menuOpenRef.current) setControlCenter(false);
  }, [isFsInstant, tel?.is_fullscreen]);

  useEffect(() => {
    type DisplaySwitchStateEvent = {
      status: "switching" | "done" | "busy" | "error";
      display_id: string;
      error?: string;
    };
    let active = true;
    const listener = listen<DisplaySwitchStateEvent>(
      "fastdesk-display-switch-state",
      ({ payload }) => {
        if (!active || !payload) return;
        if (payload.status === "switching") {
          nativeDisplaySwitchRef.current = payload.display_id;
          setNativeSwitchingDisplayId(payload.display_id);
        } else if (payload.status === "done") {
          if (nativeDisplaySwitchRef.current === payload.display_id) {
            confirmActiveDisplay(payload.display_id);
            nativeDisplaySwitchRef.current = null;
            setNativeSwitchingDisplayId(null);
          }
        } else if (payload.status === "busy") {
          flashNotice(
            tr(
              "正在切换，请稍候…",
              "Switching, please wait…"
            )
          );
        } else if (payload.status === "error") {
          if (nativeDisplaySwitchRef.current === payload.display_id) {
            nativeDisplaySwitchRef.current = null;
            setNativeSwitchingDisplayId(null);
          }
          flashNotice(
            tr(
              `切换显示器失败: ${payload.error ?? ""}`,
              `Display switch failed: ${payload.error ?? ""}`
            )
          );
        }
      }
    );
    return () => {
      active = false;
      listener.then((off) => off()).catch(() => {});
    };
  }, [isEn]);

  // Allow Escape to close Control Center and Ctrl+Cmd+1..9 / Ctrl+Alt+1..9 to switch monitor Tabs
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (sharing.current && e.key === "Escape") {
        e.preventDefault();
        void changeAgent("pause");
        return;
      }
      if (listening.current && e.key === "Escape") {
        e.preventDefault();
        voiceControl("stop");
        return;
      }
      if (menuOpen && e.key === "Escape") {
        e.preventDefault();
        setControlCenter(false);
        return;
      }
      if (keymapMode === "passthrough") return;
      const modOk = isMacClient
        ? e.ctrlKey && e.metaKey && !e.altKey
        : e.ctrlKey && e.altKey && !e.metaKey && !e.getModifierState("AltGraph");
      // Match only physical top-row Digit1..Digit9 (excluding Numpad1..Numpad9),
      // consistent with the native layer excluding VK_NUMPAD1..9.
      const digit = /^Digit([1-9])$/.exec(e.code)?.[1];
      if (modOk && !e.shiftKey && !e.isComposing && !e.defaultPrevented && digit) {
        const list = (tel?.displays ?? []).filter((d) => d.enabled !== false);
        const idx = Number(digit) - 1;
        if (tel?.stream_engine === "core" && list.length > 1 && idx < list.length) {
          e.preventDefault();
          if (!e.repeat) {
            if (switchingDisplayId || togglingDisplayId || reconfiguring) {
              flashNotice(
                tr(
                  "正在切换，请稍候…",
                  "Switching, please wait…"
                )
              );
            } else {
              handleSwitchDisplay(list[idx].id);
            }
          }
        }
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [menuOpen, isMacClient, keymapMode, isEn, tel?.displays, tel?.active_display_id, tel?.stream_engine,
      switchingDisplayId, togglingDisplayId, reconfiguring]);

  function cancelHoverIntent() {
    if (hoverTimerRef.current) {
      window.clearTimeout(hoverTimerRef.current);
      hoverTimerRef.current = null;
    }
  }

  function roomForSubmenu() {
    return (isFsInstant ?? tel?.is_fullscreen) && window.innerWidth >= 820 ? 396 : 308;
  }

  function controlsRight(edge: number) {
    const right = Math.max(12, Math.round(window.innerWidth - edge));
    // A short fullscreen bar is centered. Keep both menu columns on screen
    // when there is not enough space for the submenu to open on the right.
    if (right >= roomForSubmenu()) return right;
    const columns = window.innerWidth <= 580 ? 440 : 552;
    return Math.min(right, Math.max(12, window.innerWidth - columns));
  }

  function resolveSubmenuSide(): "left" | "right" {
    const menuEl = menuRef.current;
    if (menuEl) {
      const rect = menuEl.getBoundingClientRect();
      if (rect.width > 0) {
        return window.innerWidth - rect.right >= roomForSubmenu() ? "right" : "left";
      }
    }
    const barEl = topbarRef.current;
    const fsNow = isFsInstant ?? Boolean(tel?.is_fullscreen);
    if (fsNow && barEl) {
      const rect = barEl.getBoundingClientRect();
      if (rect.width > 0) {
        return window.innerWidth - rect.right >= roomForSubmenu() ? "right" : "left";
      }
    }
    return "left";
  }

  useLayoutEffect(() => {
    if (!menuOpen) return;
    const fsNow = isFsInstant ?? Boolean(tel?.is_fullscreen);
    const align = () => {
      const bar = topbarRef.current?.getBoundingClientRect();
      if (fsNow && bar?.width) {
        const right = controlsRight(bar.right);
        setFsMenuRight(right);
        setSubmenuSide(right >= roomForSubmenu() ? "right" : "left");
      } else {
        setSubmenuSide(resolveSubmenuSide());
      }
    };
    align();
    const observer = new ResizeObserver(align);
    if (topbarRef.current) observer.observe(topbarRef.current);
    window.addEventListener("resize", align);
    return () => {
      observer.disconnect();
      window.removeEventListener("resize", align);
    };
  }, [menuOpen, isFsInstant, tel?.is_fullscreen]);

  function setControlCenter(open: boolean, initialSubmenu: SubmenuKey = null, chooseVoice = false) {
    setVoicePicker(open && chooseVoice);
    setAgentPicker(false);
    cancelHoverIntent();
    menuOpenRef.current = open;
    setMenuOpen(open);
    setSubmenu(open ? initialSubmenu : null);
    if (open) {
      hideTopbarTip(true);
      const fsNow = isFsInstant ?? Boolean(tel?.is_fullscreen);
      if (fsNow && topbarRef.current) {
        const barRect = topbarRef.current.getBoundingClientRect();
        if (barRect.width > 0) {
          const nextRight = controlsRight(barRect.right);
          setFsMenuRight(nextRight);
          setSubmenuSide(nextRight >= roomForSubmenu() ? "right" : "left");
        }
      } else {
        setFsMenuRight(null);
        setSubmenuSide("left");
      }
      setSubmenuTop(0);
      if (chooseVoice) return;
      if (!tel?.host_os || tel.host_os === "windows") {
        refreshRemoteDpi();
      }
      refreshSessionRoutes(false);
    }
  }

  function openSubmenuAt(key: Exclude<SubmenuKey, null>, el: HTMLElement) {
    cancelHoverIntent();
    setSubmenuSide(resolveSubmenuSide());
    const maxBottom = 560;
    const h =
      key === "quality" && proCodecOpen
        ? 516
        : key === "screen" && showDisplayManager
        ? 556
        : SUBMENU_HEIGHT[key];
    const desired = Math.max(0, el.offsetTop - 4);
    const clamped = Math.max(0, Math.min(desired, maxBottom - h));
    setSubmenuTop(clamped);
    setSubmenu(key);
  }

  function scheduleSubmenuAt(
    key: SubmenuKey,
    el: HTMLElement | null,
    onOpen?: () => void
  ) {
    cancelHoverIntent();
    if (key === submenu) return;
    // Let the pointer cross intermediate rows on the way to the open panel.
    hoverTimerRef.current = window.setTimeout(() => {
      hoverTimerRef.current = null;
      if (!menuOpenRef.current) return;
      if (key && el) {
        openSubmenuAt(key, el);
        onOpen?.();
      } else {
        setSubmenu(null);
      }
    }, submenu ? 48 : 24);
  }

  function toggleShowHud() {
    const next = !showHud;
    setShowHud(next);
    showHudRef.current = next;
    try {
      localStorage.setItem("fastdesk_show_hud", String(next));
    } catch {}
    invoke("set_hud_prefs", { showHud: next }).catch(() => {});
  }

  function handleHudOpacityChange(nextPct: number) {
    const clamped = snapHudOpacity(nextPct);
    setHudOpacity(clamped);
    hudOpacityRef.current = clamped;
    try {
      localStorage.setItem("fastdesk_hud_opacity", String(clamped));
    } catch {}
    if (!showHudRef.current) {
      setShowHud(true);
      showHudRef.current = true;
      try {
        localStorage.setItem("fastdesk_show_hud", "true");
      } catch {}
      invoke("set_hud_prefs", {
        showHud: true,
        opacity: clamped / 100,
      }).catch(() => {});
    } else {
      invoke("set_hud_prefs", { opacity: clamped / 100 }).catch(() => {});
    }
  }

  async function pushStreamOptions(patch: {
    chroma444?: boolean;
    virtualDisplay?: boolean;
    privacyScreen?: boolean;
    showHud?: boolean;
    audioMuted?: boolean;
    mouseMode?: MouseMode;
    keymapMode?: KeymapMode;
    hideLocalCursor?: boolean;
  }) {
    const prev = {
      chroma444,
      virtualDisplay,
      privacyScreen,
      showHud,
      muted,
      mouseMode,
      keymapMode,
      hideLocalCursor,
    };
    const nextChroma = patch.chroma444 ?? chroma444;
    const nextV = patch.virtualDisplay ?? virtualDisplay;
    const nextP = patch.privacyScreen ?? privacyScreen;
    const nextHud = patch.showHud ?? showHud;
    const nextMuted = patch.audioMuted ?? muted;
    const nextM = patch.mouseMode ?? mouseMode;
    const nextK = patch.keymapMode ?? keymapMode;
    const nextHideCursor = patch.hideLocalCursor ?? hideLocalCursor;

    if (patch.audioMuted !== undefined) markPending("audio", 1000);
    if (
      patch.privacyScreen !== undefined ||
      patch.virtualDisplay !== undefined ||
      patch.chroma444 !== undefined
    ) {
      markPending("display", 1000);
    }
    if (patch.hideLocalCursor !== undefined) {
      markPending("cursor", 1000);
      try {
        localStorage.setItem("fastdesk_hide_local_cursor", String(nextHideCursor));
      } catch {}
    }

    setChroma444(nextChroma);
    setVirtualDisplay(nextV);
    setPrivacyScreen(nextP);
    setShowHud(nextHud);
    setMuted(nextMuted);
    setMouseMode(nextM);
    setKeymapMode(nextK);
    setHideLocalCursor(nextHideCursor);
    try {
      await invoke("update_stream_options", {
        keymapMode: nextK,
        mouseMode: nextM,
        privacyScreen: nextP,
        virtualDisplay: nextV,
        chroma444: nextChroma,
        showHud: nextHud,
        audioMuted: nextMuted,
        hideLocalCursor: nextHideCursor,
      });
    } catch (e) {
      if (patch.audioMuted !== undefined) clearPending("audio");
      if (
        patch.privacyScreen !== undefined ||
        patch.virtualDisplay !== undefined ||
        patch.chroma444 !== undefined
      ) {
        clearPending("display");
      }
      if (patch.hideLocalCursor !== undefined) {
        clearPending("cursor");
        try {
          localStorage.setItem(
            "fastdesk_hide_local_cursor",
            String(prev.hideLocalCursor)
          );
        } catch {}
      }
      setChroma444(prev.chroma444);
      setVirtualDisplay(prev.virtualDisplay);
      setPrivacyScreen(prev.privacyScreen);
      setShowHud(prev.showHud);
      setMuted(prev.muted);
      setMouseMode(prev.mouseMode);
      setKeymapMode(prev.keymapMode);
      setHideLocalCursor(prev.hideLocalCursor);
      flashNotice(tr(`设置失败: ${String(e)}`, `Update failed: ${String(e)}`));
    }
  }

  async function pushWindowOptions(patch: {
    scaleMode?: ScaleMode;
    alwaysOnTop?: boolean;
    miniMode?: boolean;
    readOnly?: boolean;
    fsPinTopbar?: boolean;
    hostMuted?: boolean;
    autoLock?: boolean;
  }) {
    const prev = { scaleMode, alwaysOnTop, miniMode, readOnly, fsPinTopbar, hostMuted, autoLock };
    const nextScale = patch.scaleMode ?? scaleMode;
    const nextTop = patch.alwaysOnTop ?? alwaysOnTop;
    const nextMini = patch.miniMode ?? miniMode;
    const nextRO = patch.readOnly ?? readOnly;
    const nextPin = patch.fsPinTopbar ?? fsPinTopbar;
    const nextHM = patch.hostMuted ?? hostMuted;
    const nextAL = patch.autoLock ?? autoLock;
    if (patch.hostMuted !== undefined) {
      markPending("hostAudio", 1000);
    }
    if (
      patch.scaleMode !== undefined ||
      patch.alwaysOnTop !== undefined ||
      patch.miniMode !== undefined ||
      patch.readOnly !== undefined ||
      patch.fsPinTopbar !== undefined ||
      patch.autoLock !== undefined
    ) {
      markPending("window", 1000);
    }
    setScaleMode(nextScale);
    setAlwaysOnTop(nextTop);
    setMiniMode(nextMini);
    setReadOnly(nextRO);
    setFsPinTopbar(nextPin);
    setHostMuted(nextHM);
    setAutoLock(nextAL);
    try {
      await invoke("update_window_options", {
        scaleMode: nextScale,
        alwaysOnTop: nextTop,
        miniMode: nextMini,
        readOnly: nextRO,
        fsPinTopbar: nextPin,
        hostMuted: patch.hostMuted !== undefined ? nextHM : null,
        autoLockOnDisconnect: patch.autoLock !== undefined ? nextAL : null,
      });
    } catch (e) {
      clearPending("window");
      clearPending("hostAudio");
      setScaleMode(prev.scaleMode);
      setAlwaysOnTop(prev.alwaysOnTop);
      setMiniMode(prev.miniMode);
      setReadOnly(prev.readOnly);
      setFsPinTopbar(prev.fsPinTopbar);
      setHostMuted(prev.hostMuted);
      setAutoLock(prev.autoLock);
      flashNotice(tr(`操作失败: ${String(e)}`, `Action failed: ${String(e)}`));
    }
  }

  async function applyStreamReconfigure(patch: {
    res?: string;
    fpsVal?: number;
    bitrateVal?: number;
    chroma?: boolean;
    virt?: boolean;
    displayModeVal?: DisplayMode;
    fecGroupSizeVal?: number;
    preferredCodecVal?: string;
    chromaProfileVal?: string;
    colorFullRangeVal?: boolean;
    vfrEnabledVal?: boolean;
  }) {
    if (reconfiguring) return;
    const prev = {
      resKey,
      fps,
      bitrateKbps,
      chroma444,
      virtualDisplay,
      privacyScreen,
      displayMode,
      fecGroupSize,
      preferredCodec,
      chromaProfile,
      colorFullRange,
      vfrEnabled,
    };
    const targetRes = patch.res ?? resKey;
    const targetFps = patch.fpsVal ?? fps;
    const targetBitrate = patch.bitrateVal ?? bitrateKbps;
    const targetChroma = patch.chroma ?? chroma444;
    const targetMode: DisplayMode =
      patch.displayModeVal ??
      (patch.virt !== undefined
        ? patch.virt
          ? displayMode === "virtual_extended"
            ? "virtual_extended"
            : "super_screen"
          : "physical_privacy"
        : displayMode);
    const targetVirt = usesVirtualDisplay(targetMode);
    const targetPriv = hidesPhysicalDisplays(targetMode);
    const targetFec = patch.fecGroupSizeVal ?? fecGroupSize;
    const targetCodec = patch.preferredCodecVal ?? preferredCodec;
    const targetChromaProfile = patch.chromaProfileVal ?? chromaProfile;
    const targetFullRange = patch.colorFullRangeVal ?? colorFullRange;
    const targetVfr = patch.vfrEnabledVal ?? vfrEnabled;
    const isProPatch =
      patch.fecGroupSizeVal !== undefined ||
      patch.preferredCodecVal !== undefined ||
      patch.chromaProfileVal !== undefined ||
      patch.colorFullRangeVal !== undefined ||
      patch.vfrEnabledVal !== undefined;

    markPending("display", 4000);
    if (isProPatch) markPending("proCodec", 3000);
    setResKey(targetRes);
    setFps(targetFps);
    setBitrateKbps(targetBitrate);
    setChroma444(targetChroma);
    setDisplayMode(targetMode);
    setVirtualDisplay(targetVirt);
    setPrivacyScreen(targetPriv);
    setFecGroupSize(targetFec);
    setPreferredCodec(targetCodec);
    setChromaProfile(targetChromaProfile);
    setColorFullRange(targetFullRange);
    setVfrEnabled(targetVfr);
    setReconfiguring(true);

    let w = 0;
    let h = 0;
    if (targetRes !== "match") {
      const parts = targetRes.split("x").map(Number);
      w = parts[0] || 2560;
      h = parts[1] || 1600;
    }

    try {
      const invokePayload: Record<string, unknown> = {
        width: w,
        height: h,
        fps: targetFps,
        bitrateKbps: targetBitrate,
        chroma444: targetChroma,
        virtualDisplay: targetVirt,
        displayMode: targetMode,
      };
      if (patch.fecGroupSizeVal !== undefined) {
        invokePayload.fecGroupSize = patch.fecGroupSizeVal;
      }
      if (patch.preferredCodecVal !== undefined) {
        invokePayload.preferredCodec = patch.preferredCodecVal;
      }
      if (patch.chromaProfileVal !== undefined) {
        invokePayload.chromaProfile = patch.chromaProfileVal;
      }
      if (patch.colorFullRangeVal !== undefined) {
        invokePayload.colorFullRange = patch.colorFullRangeVal;
      }
      if (patch.vfrEnabledVal !== undefined) {
        invokePayload.vfrEnabled = patch.vfrEnabledVal;
      }

      const result = await invoke<{
        width?: number;
        height?: number;
        fps?: number;
        display_mode?: DisplayMode;
        dpi_percent?: number | null;
        fec_group_size?: number;
        preferred_codec?: string;
        chroma_profile?: string;
        color_full_range?: boolean;
        vfr_enabled?: boolean;
        requires_reconnect?: boolean;
      }>("reconfigure_stream", invokePayload);
      const appliedMode = result?.display_mode ?? targetMode;
      markPending("display", 1000);
      if (isProPatch) markPending("proCodec", 1000);
      setDisplayMode(appliedMode);
      setVirtualDisplay(usesVirtualDisplay(appliedMode));
      setPrivacyScreen(hidesPhysicalDisplays(appliedMode));
      if (typeof result?.fec_group_size === "number") {
        setFecGroupSize(result.fec_group_size);
      }
      if (typeof result?.preferred_codec === "string" && result.preferred_codec) {
        setPreferredCodec(result.preferred_codec);
      }
      if (typeof result?.chroma_profile === "string" && result.chroma_profile) {
        setChromaProfile(result.chroma_profile);
      }
      if (typeof result?.color_full_range === "boolean") {
        setColorFullRange(result.color_full_range);
      }
      if (typeof result?.vfr_enabled === "boolean") {
        setVfrEnabled(result.vfr_enabled);
      }
      if (typeof result?.dpi_percent === "number" && result.dpi_percent >= 100) {
        setDpiPct(result.dpi_percent);
      } else if (isWindowsHost && !isProPatch) {
        refreshRemoteDpi();
      }
      if (result?.requires_reconnect === true) {
        flashNotice(tr("已保存，重连后生效", "Saved, applies on reconnect"));
      } else if (patch.fecGroupSizeVal !== undefined) {
        const fecLbl =
          targetFec === 0
            ? tr("关闭", "Off")
            : targetFec === 8
            ? tr("轻度", "Light")
            : targetFec === 2
            ? tr("强", "Strong")
            : tr("均衡", "Balanced");
        flashNotice(tr(`丢包恢复：${fecLbl}`, `Loss recovery: ${fecLbl}`));
      } else if (patch.vfrEnabledVal !== undefined) {
        flashNotice(
          targetVfr
            ? tr("已开启静止降帧 (VFR)", "Idle VFR enabled")
            : tr("已关闭静止降帧 (VFR)", "Idle VFR disabled")
        );
      } else if (
        patch.preferredCodecVal !== undefined ||
        patch.chromaProfileVal !== undefined ||
        patch.colorFullRangeVal !== undefined
      ) {
        flashNotice(tr("编解码偏好已更新", "Codec preferences updated"));
      } else if (patch.displayModeVal) {
        if (appliedMode === "physical_privacy" && prev.displayMode === "physical") {
          flashNotice(tr("已开启防窥", "Privacy screen on"));
        } else if (appliedMode === "physical" && prev.displayMode === "physical_privacy") {
          flashNotice(tr("已关闭防窥", "Privacy screen off"));
        } else if (appliedMode === "physical_privacy") {
          flashNotice(tr("已切换到物理屏，防窥已开启", "Switched to Physical Display; privacy screen on"));
        } else {
          flashNotice(
            tr(
              `已切换至 ${displayModeLabel(appliedMode, false)}`,
              `Switched to ${displayModeLabel(appliedMode, true)}`
            )
          );
        }
      } else {
        flashNotice(
          tr(
            `已切换 ${targetRes === "match" ? "匹配本机" : targetRes} · ${targetFps} Hz`,
            `Applied ${targetRes === "match" ? "Match Host" : targetRes} · ${targetFps} Hz`
          )
        );
      }
    } catch (e) {
      clearPending("display");
      if (isProPatch) clearPending("proCodec");
      setResKey(prev.resKey);
      setFps(prev.fps);
      setBitrateKbps(prev.bitrateKbps);
      setChroma444(prev.chroma444);
      setDisplayMode(prev.displayMode);
      setVirtualDisplay(prev.virtualDisplay);
      setPrivacyScreen(prev.privacyScreen);
      setFecGroupSize(prev.fecGroupSize);
      setPreferredCodec(prev.preferredCodec);
      setChromaProfile(prev.chromaProfile);
      setColorFullRange(prev.colorFullRange);
      setVfrEnabled(prev.vfrEnabled);
      flashNotice(tr(`切换失败: ${String(e)}`, `Apply failed: ${String(e)}`));
    } finally {
      setReconfiguring(false);
    }
  }

  function confirmActiveDisplay(displayId: string) {
    // The native command updates telemetry before acknowledging. An earlier
    // poll may still be in flight with the previous display.
    acceptedTelemetryPollRef.current = telemetryPollRef.current;
    setTel((cur) => cur?.active ? { ...cur, active_display_id: displayId } : cur);
  }

  async function handleSwitchDisplay(displayId: string) {
    if (localDisplaySwitchRef.current || nativeDisplaySwitchRef.current ||
        togglingDisplayId || reconfiguring || displayId === tel?.active_display_id) return;
    const request = { displayId };
    localDisplaySwitchRef.current = request;
    setLocalSwitchingDisplayId(request.displayId);
    try {
      const res = await invoke<{ active_display_id?: string }>("switch_remote_display", { displayId });
      if (localDisplaySwitchRef.current === request) {
        confirmActiveDisplay(res?.active_display_id || displayId);
      }
    } catch (e) {
      if (localDisplaySwitchRef.current === request) {
        flashNotice(tr(`切换显示器失败: ${String(e)}`, `Display switch failed: ${String(e)}`));
      }
    } finally {
      if (localDisplaySwitchRef.current === request) {
        localDisplaySwitchRef.current = null;
        setLocalSwitchingDisplayId(null);
      }
    }
  }

  async function handleToggleAuxWindow(displayId: string, label?: string) {
    if (openingAuxId) return;
    const alreadyOpen = (tel?.open_aux_display_ids ?? []).includes(displayId);
    setOpeningAuxId(displayId);
    try {
      const dispTxt = loc(label || displayId);
      if (alreadyOpen) {
        await invoke("close_aux_display_window", { displayId });
        flashNotice(tr(`已关闭独立窗口 · ${dispTxt}`, `Closed window · ${dispTxt}`));
      } else {
        await invoke("open_aux_display_window", { displayId });
        flashNotice(tr(`已在新窗口同步打开 · ${dispTxt}`, `Opened in new window · ${dispTxt}`));
      }
    } catch (e) {
      flashNotice(tr(`独立窗口操作失败: ${String(e)}`, `Window action failed: ${String(e)}`));
    } finally {
      setOpeningAuxId(null);
    }
  }

  async function handleSetDisplayEnabled(
    displayId: string,
    enabled: boolean,
    label?: string
  ) {
    if (togglingDisplayId || reconfiguring) return;
    setTogglingDisplayId(displayId);
    markPending("display", 3500);
    const dispTxt = loc(label || displayId);
    try {
      await invoke("set_remote_display_enabled", { displayId, enabled });
      markPending("display", 800);
      flashNotice(
        enabled
          ? tr(`已开启显示器 · ${dispTxt}`, `Enabled display · ${dispTxt}`)
          : tr(`已关闭显示器 · ${dispTxt}`, `Disabled display · ${dispTxt}`)
      );
    } catch (e) {
      clearPending("display");
      flashNotice(
        enabled
          ? tr(`开启失败: ${String(e)}`, `Enable failed: ${String(e)}`)
          : tr(`关闭失败: ${String(e)}`, `Disable failed: ${String(e)}`)
      );
    } finally {
      setTogglingDisplayId(null);
    }
  }

  async function applyRemoteDpi(percent: number) {
    const prev = dpiPct;
    setDpiPct(percent);
    try {
      const res = await invoke<{ ok: boolean; percent: number }>(
        "set_remote_display_scale",
        { percent }
      );
      if (res?.percent) setDpiPct(res.percent);
      flashNotice(tr(`远端缩放已设为 ${percent}%`, `Remote scale set to ${percent}%`));
    } catch (e) {
      setDpiPct(prev);
      flashNotice(tr(`缩放修改失败: ${String(e)}`, `Scale update failed: ${String(e)}`));
    }
  }

  function handleSelectFilter(mode: number) {
    const next = pushDisplayFilter(mode, filterStrengthRef.current);
    setFilterMode(next.mode);
    setFilterStrength(next.strength);
    filterModeRef.current = next.mode;
    filterStrengthRef.current = next.strength;
    const preset = getDisplayFilterPreset(next.mode);
    flashNotice(
      next.mode === 0
        ? tr("已恢复原画", "Display filter off")
        : tr(`画面滤镜：${preset.zh}`, `Filter: ${preset.en}`)
    );
  }

  function handleFilterStrengthChange(pct: number) {
    const next = pushDisplayFilter(filterModeRef.current, pct);
    setFilterMode(next.mode);
    setFilterStrength(next.strength);
    filterModeRef.current = next.mode;
    filterStrengthRef.current = next.strength;
  }

  async function disconnect() {
    setControlCenter(false);
    await invoke("close_stream_window");
  }

  function onDragStart(e: React.MouseEvent) {
    if (e.button !== 0 || tel?.is_fullscreen) return;
    dragOrigin.current = { x: e.screenX, y: e.screenY };
    let ended = false;
    invoke("set_topbar_dragging", { dragging: true }).catch(() => {});
    const onMove = (ev: MouseEvent) => {
      if (!dragOrigin.current || ended) return;
      const dx = ev.screenX - dragOrigin.current.x;
      const dy = ev.screenY - dragOrigin.current.y;
      if (dx !== 0 || dy !== 0) {
        dragOrigin.current = { x: ev.screenX, y: ev.screenY };
        invoke("move_stream_window", { dx, dy }).catch(() => {});
      }
    };
    const onEnd = () => {
      if (ended) return;
      ended = true;
      dragOrigin.current = null;
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onEnd);
      window.removeEventListener("blur", onEnd);
      invoke("set_topbar_dragging", { dragging: false }).catch(() => {});
    };
    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onEnd);
    window.addEventListener("blur", onEnd);
  }

  const isFs = isFsInstant ?? Boolean(tel?.is_fullscreen);
  const isWindowsHost = !tel?.host_os || tel.host_os === "windows";
  const canVirtualDisplay = tel?.supports_virtual_display ?? isWindowsHost;
  const canPrivacyScreen = tel?.supports_privacy_screen ?? isWindowsHost;
  const isCoreEngine = tel?.stream_engine !== "apollo";
  const allRemoteDisplays = tel?.displays ?? [];
  const remoteDisplays = allRemoteDisplays.filter((d) => d.enabled !== false);
  const inactiveDisplays = allRemoteDisplays.filter((d) => d.enabled === false);
  // Only the host's reported display can be marked active, even during a switch.
  const activeDisplayId = tel?.active_display_id || "";
  const openAuxSet = new Set(tel?.open_aux_display_ids ?? []);
  const showMultiMonitorTabs = isCoreEngine && remoteDisplays.length > 1;
  const displaySwitcherDisabled = reconfiguring || Boolean(togglingDisplayId);
  useEffect(() => {
    if (isFs && tel?.active && showMultiMonitorTabs && !displaySwitcherDisabled) return;
    if (!isFs || !tel?.active) fsCapsuleHoveredRef.current = false;
    setDisplayPickerActive(false);
  }, [isFs, tel?.active, showMultiMonitorTabs, displaySwitcherDisabled, setDisplayPickerActive]);

  useEffect(() => {
    if (!isFs) return;
    const handleWindowBlur = () => {
      const wasPickerActive = fsDisplayPickerActiveRef.current;
      fsCapsuleHoveredRef.current = false;
      if (
        document.activeElement instanceof HTMLSelectElement &&
        topbarRef.current?.contains(document.activeElement)
      ) {
        document.activeElement.blur();
      }
      if (wasPickerActive || fsDisplayPickerActiveRef.current) {
        setDisplayPickerActive(false);
      } else {
        syncFsTopbarHover();
      }
    };
    window.addEventListener("blur", handleWindowBlur);
    return () => window.removeEventListener("blur", handleWindowBlur);
  }, [isFs, setDisplayPickerActive, syncFsTopbarHover]);
  const showDisplayManager =
    isCoreEngine &&
    (remoteDisplays.length > 1 ||
      (isWindowsHost && displayMode !== "super_screen" && inactiveDisplays.length > 0));
  const isSuperMode = canVirtualDisplay && displayMode === "super_screen";
  const isPhysicalMode =
    canVirtualDisplay &&
    (displayMode === "physical" || displayMode === "physical_privacy");
  const isVirtualExtMode = canVirtualDisplay && displayMode === "virtual_extended";
  const shieldLit =
    isSuperMode ||
    (isPhysicalMode && displayMode === "physical_privacy") ||
    (!canVirtualDisplay && privacyScreen);
  const screenLabel = displayModeLabel(displayMode, isEn);
  const activeResDisplay =
    tel?.width && tel?.height ? `${tel.width}×${tel.height}` : resKey;
  const isRelayLink = tel?.link_mode === "relay" || activeRouteKind === "p2p_relay";
  const topbarRouteBadge = (() => {
    const rk = tel?.active_route_kind || activeRouteKind;
    const lm = tel?.link_mode || "";
    if (rk === "lan_direct") {
      return tr("局域网", "LAN");
    }
    if (rk === "p2p_direct") {
      if (lm === "relay") return tr("加密中继", "Relay");
      if (lm === "lan") return tr("局域网", "LAN");
      return tr("P2P 直连", "P2P Direct");
    }
    if (rk === "tailscale") {
      if (lm === "relay") return tr("Tailscale 中继", "Tailscale Relay");
      return "Tailscale";
    }
    if (rk === "p2p_relay" || lm === "relay") {
      if (tel?.active_route_label && tel.active_route_label.trim().length > 0) {
        return loc(tel.active_route_label.trim());
      }
      return tr("加密中继", "Relay");
    }
    if (tel?.active_route_label && tel.active_route_label.trim().length > 0) {
      return loc(tel.active_route_label.trim());
    }
    return lm === "lan" ? tr("局域网", "LAN") : tr("P2P 直连", "P2P Direct");
  })();
  const topbarRttText = tel?.active_rtt_ms != null ? `${tel.active_rtt_ms} ms` : "-- ms";
  const scalePills = dpiAvailable.length > 0 ? dpiAvailable : [100, 125, 150, 175, 200];
  const activeBitDepth: "auto" | "10" | "8" = chromaProfile.endsWith("_10")
    ? "10"
    : chromaProfile.endsWith("_8")
    ? "8"
    : "auto";

  function composeOrbChromaProfile(
    sub444: boolean,
    depth: "auto" | "10" | "8"
  ): string {
    if (depth === "10") return sub444 ? "444_10" : "420_10";
    if (depth === "8") return sub444 ? "444_8" : "420_8";
    return "auto";
  }

  const proCodecTag = (() => {
    const chromaRaw = (tel?.chroma || "").toUpperCase();
    const codecPart =
      preferredCodec === "av1"
        ? "AV1"
        : preferredCodec === "h264"
        ? "H.264"
        : preferredCodec === "hevc"
        ? "HEVC"
        : chromaRaw.includes("AV1")
        ? "AV1"
        : chromaRaw.includes("264") || chromaRaw.includes("AVC")
        ? "H.264"
        : "HEVC";
    const depthPart =
      codecPart === "H.264"
        ? "8b"
        : chromaProfile.endsWith("_10")
        ? "10b"
        : chromaProfile.endsWith("_8")
        ? "8b"
        : chromaRaw.includes("10")
        ? "10b"
        : "8b";
    return `${codecPart} ${depthPart}`;
  })();

  const overlayRef = useOrbGlass(Boolean(tel?.active), isFs, isMacClient);

  const openVoiceControls = useRef<() => void>(() => {});
  openVoiceControls.current = () => {
    if (tel?.active && !menuOpenRef.current) void setControlCenter(true);
  };
  const canSpeak = isMacClient && Boolean(tel?.active) && isCoreEngine &&
    !readOnly && !tel?.read_only && !miniMode && !tel?.mini_mode && streamHealth.status === "connected";

  useEffect(() => {
    if (voicePicker && (!canSpeak || switchingDisplayId)) setControlCenter(false);
  }, [voicePicker, canSpeak, switchingDisplayId]);

  useEffect(() => {
    if (canSpeak && isWindowsHost) {
      void invoke<boolean>("windows_text_paste", { enabled: null })
        .then(enabled => setPasteLongText(!!enabled))
        .catch(() => setPasteLongText(false));
    }
  }, [canSpeak, isWindowsHost]);

  async function changeAgent(operation: "allow" | "forbid" | "pause" | "resume") {
    setControlCenter(false);
    try {
      setAgent(await invoke<AgentStatus>("control_local_agent", { operation }));
      if (operation === "allow") flashNotice(tr("已允许，以后一直有效", "Allowed until you turn it off"));
    } catch {
      flashNotice(tr("没有成功，请重试", "That did not work. Try again."));
    }
  }
  const agentBusy = agent.activity !== "idle";

  useEffect(() => {
    if (!isMacClient || !tel?.active) return;
    let mounted = true;
    const refresh = () => {
      void invoke<AgentStatus>("control_local_agent", { operation: "status" })
        .then(status => { if (mounted) setAgent(status); })
        .catch(() => { if (mounted) setAgent(NO_AGENT); });
    };
    const subscription = listen("fastdesk-agent-state", refresh);
    refresh();
    // Waiting and idle follow from elapsed time, so there is no event for them.
    const timer = agentBusy ? window.setInterval(refresh, 1000) : 0;
    return () => {
      mounted = false;
      window.clearInterval(timer);
      void subscription.then(off => off());
    };
  }, [isMacClient, tel?.active, agentBusy, menuOpen]);

  useEffect(() => {
    if (!agentBusy) return;
    syncFsTopbarHover(true);
    return () => syncFsTopbarHover();
  }, [agentBusy, syncFsTopbarHover]);

  function startVoice(cloud: boolean) {
    if (!canSpeak || switchingDisplayId) return;
    setControlCenter(false);
    voiceControl((cloud ? "cloud-" : "") + (isEn ? "en-US" : "zh-CN"));
  }

  function voiceControl(operation: string) {
    hideTopbarTip(true);
    if (operation === "stop") setVoice(null);
    invoke("control_voice", { operation }).catch(() => {
      flashNotice(tr("语音暂不可用", "Voice unavailable"));
    });
  }

  useEffect(() => {
    if (!isMacClient) return;
    const subscription = listen<VoiceState>("fastdesk-voice", ({ payload }) => {
      if (payload.controls) {
        openVoiceControls.current();
        return;
      }
      if (payload.failed) flashNotice(payload.message || tr("语音操作失败", "Voice action failed"));
      setVoice(payload.visible && !payload.failed ? payload : null);
    });
    return () => {
      void subscription.then((off) => off());
      if (listening.current) void invoke("control_voice", { operation: "stop" });
    };
  }, [isMacClient, isEn]);

  const voiceVisible = !!voice;
  useEffect(() => {
    if (!voiceVisible) return;
    if (!canSpeak || switchingDisplayId || menuOpen) {
      voiceControl("stop");
      return;
    }
    syncFsTopbarHover(true);
    return () => syncFsTopbarHover();
  }, [voiceVisible, canSpeak, switchingDisplayId, menuOpen, syncFsTopbarHover]);

  // Never render stale topbar chrome when no remote session is active (prevents orphaned ghost bar)
  if (!tel || !tel.active) {
    return null;
  }

  const hostName = resolveOrbHostName(tel.host_name);
  const fsCapsuleVisible = fsPinTopbar || streamHealth.status !== "connected" || voiceVisible || fsBarVisible || fsDisplayPickerActive || menuOpen || Boolean(betterRouteOffer);

  const topbarElement = (
    <div
      ref={topbarRef}
      className={`stream-topbar ${voice ? "voice-active" : ""} ${
        isFs
          ? `fs-capsule ${fsCapsuleVisible ? "fs-shown" : "fs-hidden"}`
          : isMacClient
          ? "mac-windowed"
          : ""
      }`}
      onMouseEnter={
        isFs
          ? undefined
          : () => invoke("set_topbar_hover", { hovered: true }).catch(() => {})
      }
      onMouseLeave={
        isFs
          ? undefined
          : () => syncFsTopbarHover()
      }
    >
      <div className="topbar-left">
        <span className="topbar-host" title={hostName} onMouseDown={onDragStart}>{hostName}</span>
        {!isCoreEngine && (
          <span
            className="topbar-link-pill"
            title={tr("兼容模式 (Apollo)", "Compatibility Mode (Apollo)")}
          >
            Apollo
          </span>
        )}

          <div className="topbar-vdiv" />

          <button
            className={`topbar-display-pill ${
              menuOpen && submenu === "screen" ? "active" : ""
            }`}
            aria-label={
              isWindowsHost
                ? tr("调整远端分辨率、缩放百分比与输出屏", "Adjust resolution, DPI scaling & display mode")
                : tr("调整远端显示分辨率", "Adjust remote display resolution")
            }
            onMouseEnter={(e) =>
              showTopbarTip(
                e.currentTarget,
                tr("显示与分辨率设置", "Display & Resolution"),
                isWindowsHost
                  ? tr("点击切换分辨率、DPI 缩放与物理/虚拟输出屏", "Switch resolution, DPI scaling & display mode")
                  : tr("点击调整远端显示分辨率与输出模式", "Adjust remote resolution & display mode")
              )
            }
            onMouseLeave={() => hideTopbarTip()}
            onClick={() => {
              hideTopbarTip(true);
              menuOpen && submenu === "screen"
                ? setControlCenter(false)
                : setControlCenter(true, "screen");
            }}
          >
            <Monitor size={14} strokeWidth={1.75} />
            <span className="topbar-pill-text">
              {canVirtualDisplay && (
                <span className="topbar-pill-extra">{screenLabel}</span>
              )}
              <span className="fd-num">{activeResDisplay}</span>
              {isWindowsHost && (
                <span className="topbar-pill-extra fd-num">{dpiPct}%</span>
              )}
            </span>
          </button>

          {showMultiMonitorTabs && (() => {
            const openAuxDisplay =
              remoteDisplays.find((d) => openAuxSet.has(d.id)) ?? null;
            const otherDisplay =
              remoteDisplays.find((d) => d.id !== activeDisplayId) ?? null;
            const popTarget = openAuxDisplay ?? otherDisplay;
            const hasAuxOpen = openAuxSet.size > 0;
            const popTargetIdx = popTarget
              ? remoteDisplays.findIndex((d) => d.id === popTarget.id)
              : -1;
            const popTargetLabel = popTarget
              ? loc(popTarget.name) || tr(`显示器 ${popTargetIdx + 1}`, `Display ${popTargetIdx + 1}`)
              : tr("另一屏幕", "Other Display");
            return (
              <div className="topbar-mon-strip">
                <DisplaySwitcher
                  displays={remoteDisplays}
                  activeId={activeDisplayId}
                  switchingId={switchingDisplayId}
                  disabled={displaySwitcherDisabled}
                  isMac={isMacClient}
                  shortcutsEnabled={keymapMode === "office_smart"}
                  onSelect={handleSwitchDisplay}
                  onPickerInteraction={isFs ? setDisplayPickerActive : undefined}
                />
                {popTarget && (
                  <button
                    type="button"
                    className={`topbar-mon-pop-fixed ${hasAuxOpen ? "open" : ""}`}
                    disabled={Boolean(openingAuxId)}
                    title={
                      hasAuxOpen
                        ? tr(`关闭 ${popTargetLabel} 的独立同步窗口`, `Close separate window for ${popTargetLabel}`)
                        : tr(`在新窗口同时打开 ${popTargetLabel}（双窗口看多屏）`, `Open ${popTargetLabel} in a second window`)
                    }
                    onClick={() => handleToggleAuxWindow(popTarget.id, popTargetLabel)}
                  >
                    <AppWindow size={11.5} strokeWidth={1.85} />
                  </button>
                )}
              </div>
            );
          })()}

          {readOnly && (
            <button
              className="topbar-link-pill readonly"
              aria-label={tr("关闭只读模式", "Exit View Only mode")}
              title={tr("点击关闭只读模式", "Click to exit View Only mode")}
              onClick={() => pushWindowOptions({ readOnly: false })}
            >
              <Eye size={14} aria-hidden="true" />
              <span>{tr("只读", "View Only")}</span>
            </button>
          )}
        </div>

        <div className="topbar-drag-fill" onMouseDown={onDragStart}>
          {voice ? (
            <div className="topbar-voice" onMouseDown={(e) => e.stopPropagation()}>
              {voice.cloud
                ? <Cloud size={16} aria-label={tr("云端原声", "Cloud voice")} />
                : <AudioLines size={16} />}
              <span role="status" title={voice.message}>
                {voice.prompt === "type" ? tr("确认输入 ", "Insert ") : ""}{voice.message}
              </span>
              {voice.prompt ? (
                <>
                  <button type="button" className="topbar-icon-btn active"
                    aria-label={tr("确认", "Confirm")} onClick={() => voiceControl("confirm")}>
                    <Check size={16} />
                  </button>
                  <button type="button" className="topbar-icon-btn"
                    aria-label={tr("取消", "Cancel")} onClick={() => voiceControl("cancel")}>
                    <X size={15} />
                  </button>
                </>
              ) : (
                <>
                {voice.full && !voice.cloud && (
                  <button type="button" className={voice.direct ? "topbar-icon-btn active" : "topbar-icon-btn"}
                    aria-pressed={voice.direct} aria-label={tr("直接发送", "Send directly")}
                    title={voice.direct ? tr("直接发送已开启", "Send directly is on") : tr("发送前需确认", "Confirm before sending")}
                    onClick={() => voiceControl("returnPolicy")}>
                    <Zap size={15} />
                  </button>
                )}
                <button type="button" className={voice.full ? "topbar-icon-btn active" : "topbar-icon-btn"}
                  aria-pressed={voice.full} aria-label={tr("完全访问", "Full Access")}
                  title={voice.cloud
                    ? tr("完全访问 · 按回车前不再确认", "Full Access · Skip Return confirmation")
                    : tr("完全访问 · 直接输入", "Full Access · Insert directly")}
                  onClick={() => voiceControl("access")}>
                  <ShieldCheck size={16} />
                </button>
                </>
              )}
            </div>
          ) : streamHealth.status === "reconnecting" ? (
            <span className="topbar-health-pill reconnecting" data-testid="topbar-health-reconnecting">
              <RefreshCw size={11.5} className="fd-spin" />
              <span>
                {tr(
                  `重连中 (${streamHealth.attempt || 1})...`,
                  `Reconnecting (${streamHealth.attempt || 1})...`
                )}
              </span>
            </span>
          ) : streamHealth.status === "disconnected" || streamHealth.status === "taken_over" ? (
            <span className="topbar-health-pill disconnected" data-testid={`topbar-health-${streamHealth.status}`}>
              <span className="topbar-health-text" title={streamHealth.message}>
                {streamHealth.status === "disconnected"
                  ? tr("连接已断开", "Disconnected")
                  : tr(
                      `已被${streamHealth.message ? ` ${streamHealth.message} ` : "另一台设备"}接手`,
                      `Taken over by ${streamHealth.message || "another device"}`
                    )}
              </span>
              <button
                type="button"
                className="topbar-reconnect-btn"
                onMouseDown={(e) => e.stopPropagation()}
                onClick={() => {
                  streamHealthStatusRef.current = "reconnecting";
                  setStreamHealth({
                    status: "reconnecting",
                    attempt: 1,
                    max_attempts: 20,
                    message: "",
                  });
                  invoke("reconnect_active_stream").catch((err) => {
                    streamHealthStatusRef.current = "disconnected";
                    setStreamHealth({
                      status: "disconnected",
                      attempt: 20,
                      max_attempts: 20,
                      message: String(err),
                    });
                    flashNotice(String(err));
                  });
                }}
              >
                {streamHealth.status === "taken_over" ? tr("接回", "Take back") : tr("重连", "Reconnect")}
              </button>
            </span>
          ) : notice || reconfiguring || switchingRoute || switchingDisplayId || tel?.last_shortcut ? (
            <span className="topbar-shortcut-flash">
              {switchingRoute
                ? tr("正在切换线路...", "Switching route...")
                : reconfiguring
                ? tr("正在调整画面...", "Adjusting video...")
                : notice
                ? notice
                : switchingDisplayId
                ? tr("正在切换远端显示器...", "Switching remote display...")
                : tel?.last_shortcut}
            </span>
          ) : (
            <button
              className={`topbar-status-mid topbar-route-trigger ${
                isRelayLink ? "relay" : ""
              } ${menuOpen && submenu === "network" ? "active" : ""}`}
              aria-label={tr("查看并切换线路", "View and switch routes")}
              onMouseEnter={(e) =>
                showTopbarTip(
                  e.currentTarget,
                  tr("线路与画面诊断", "Route & Stream Diagnostics"),
                  tr(`切换线路 · ${topbarRouteBadge}`, `Switch route · ${topbarRouteBadge}`)
                )
              }
              onMouseLeave={() => hideTopbarTip()}
              onMouseDown={(e) => e.stopPropagation()}
              onClick={() => {
                hideTopbarTip(true);
                menuOpen && submenu === "network"
                  ? setControlCenter(false)
                  : setControlCenter(true, "network");
              }}
            >
              <SignalBarsIcon relay={isRelayLink} />
              <span className="topbar-route-label">{topbarRouteBadge}</span>
              <span className="topbar-rtt-slot fd-num">{topbarRttText}</span>
              <span className="topbar-time-slot fd-num">
                {formatDuration(tel?.elapsed_secs ?? 0)}
              </span>
            </button>
          )}
        </div>

        <div className="topbar-right">
          {canPrivacyScreen && (() => {
            const shieldTitle = isSuperMode
              ? tr("防窥已自动开启", "Privacy screen on")
              : isPhysicalMode
              ? displayMode === "physical_privacy"
                ? tr("防窥已开启", "Privacy screen on")
                : tr("防窥", "Privacy screen")
              : isVirtualExtMode
              ? tr("扩展屏模式下物理屏保持点亮", "Monitors stay on in Extended mode")
              : privacyScreen
              ? tr("防窥已开启", "Privacy screen on")
              : tr("开启防窥", "Turn on privacy screen");
            const shieldSub = isSuperMode
              ? tr("虚拟屏模式下远端物理屏自动熄灭", "Host monitors turn off in Virtual Display mode")
              : isPhysicalMode
              ? displayMode === "physical_privacy"
                ? tr("点击恢复被控端物理显示器亮屏", "Click to wake host physical monitors")
                : tr("开启防窥，远端物理屏熄灭", "Turn on privacy screen; host monitors go dark")
              : isVirtualExtMode
              ? tr("切换到虚拟屏并开启防窥", "Switch to Virtual Display with privacy screen")
              : tr("开关防窥", "Toggle privacy screen");
            return (
              <button
                data-testid="topbar-shield-btn"
                className={`topbar-icon-btn ${shieldLit ? "active" : ""} ${
                  isSuperMode ? "shield-steady" : ""
                } ${shieldLockedPulse ? "shield-pulse" : ""}`}
                aria-label={shieldTitle}
                onMouseEnter={(e) => showTopbarTip(e.currentTarget, shieldTitle, shieldSub)}
                onMouseLeave={() => hideTopbarTip()}
                onClick={() => {
                  hideTopbarTip(true);
                  if (isSuperMode) {
                    setShieldLockedPulse(true);
                    window.setTimeout(() => setShieldLockedPulse(false), 260);
                    return;
                  }
                  if (isPhysicalMode) {
                    applyStreamReconfigure({
                      displayModeVal:
                        displayMode === "physical_privacy"
                          ? "physical"
                          : "physical_privacy",
                    });
                    return;
                  }
                  if (isVirtualExtMode) {
                    applyStreamReconfigure({ displayModeVal: "super_screen" });
                    return;
                  }
                  pushStreamOptions({ privacyScreen: !privacyScreen });
                }}
              >
                <Shield size={15} strokeWidth={1.75} />
              </button>
            );
          })()}

          <button
            data-testid="topbar-host-mute-btn"
            className={`topbar-icon-btn topbar-host-mute-btn ${hostMuted ? "active" : ""}`}
            aria-label={
              hostMuted
                ? tr("远端物理扬声器已静音", "Remote host speakers muted")
                : tr("静音远端物理扬声器", "Mute remote host speakers")
            }
            onMouseEnter={(e) =>
              showTopbarTip(
                e.currentTarget,
                hostMuted
                  ? tr("远端物理扬声器已静音", "Remote host speakers muted")
                  : tr("静音远端物理扬声器", "Mute remote host speakers"),
                hostMuted
                  ? tr("点击恢复被控端外放声音（断开也会自动恢复）", "Click to unmute host speakers (auto-restored on disconnect)")
                  : tr("让被控电脑本地不再外放，不影响本机收听", "Silence the host's speakers without muting your device")
              )
            }
            onMouseLeave={() => hideTopbarTip()}
            onClick={() => {
              hideTopbarTip(true);
              pushWindowOptions({ hostMuted: !hostMuted });
            }}
          >
            <MonitorSpeaker size={15} strokeWidth={1.75} />
          </button>

          {agentBusy ? (
            <button type="button" className={`topbar-icon-btn fd-agent-turn ${agent.activity}`} data-testid="agent-turn"
              title={agent.activity === "paused" ? tr("让 AI 继续", "Let AI continue")
                : agent.activity === "waiting" ? tr("你停手后 AI 会继续。点击暂停", "AI continues when you stop. Click to pause.")
                : tr("AI 正在操作。点击暂停", "AI is working. Click to pause.")}
              onClick={() => void changeAgent(agent.activity === "paused" ? "resume" : "pause")}>
              {agent.activity === "paused" ? <Play size={15} /> : <Pause size={15} />}
              <span>{agent.activity === "paused" ? tr("让 AI 继续", "Resume AI")
                : agent.activity === "waiting" ? tr("AI 等待中", "AI waiting") : tr("AI 操作中", "AI working")}</span>
            </button>
          ) : canSpeak && (
            <button type="button" data-testid="topbar-voice-btn"
              className={voice || voicePicker ? "topbar-icon-btn active" : "topbar-icon-btn"}
              aria-expanded={voicePicker}
              aria-haspopup="dialog"
              aria-label={voice ? tr("退出语音", "Stop listening") : tr("语音控制", "Voice control")}
              title={voice ? tr("退出语音", "Stop listening") : tr("语音控制", "Voice control")}
              onClick={() => {
                if (voice) voiceControl("stop");
                else setControlCenter(!voicePicker, null, true);
              }}>
              {voice ? <MicOff size={15} /> : <Mic size={15} />}
            </button>
          )}

          <button
            data-testid="topbar-local-mute-btn"
            className={`topbar-icon-btn ${muted ? "active" : ""}`}
            aria-label={
              muted
                ? tr("本机播放已静音", "Local playback muted")
                : tr("静音本机播放", "Mute local playback")
            }
            onMouseEnter={(e) =>
              showTopbarTip(
                e.currentTarget,
                muted
                  ? tr("本机播放已静音", "Local playback muted")
                  : tr("静音本机播放", "Mute local playback"),
                muted
                  ? tr("点击恢复当前设备接收远端声音", "Click to hear remote audio on this device")
                  : tr("仅静音当前设备，不影响远端物理扬声器", "Silence playback on this device only")
              )
            }
            onMouseLeave={() => hideTopbarTip()}
            onClick={() => {
              hideTopbarTip(true);
              pushStreamOptions({ audioMuted: !muted });
            }}
          >
            {muted ? <VolumeX size={15} /> : <Volume2 size={15} />}
          </button>

          {isFs && (
            <button
              type="button"
              data-testid="topbar-pin-btn"
              className={fsPinTopbar ? "topbar-icon-btn active" : "topbar-icon-btn"}
              aria-pressed={fsPinTopbar}
              aria-label={tr("固定顶栏", "Pin toolbar")}
              title={fsPinTopbar ? tr("取消固定", "Unpin toolbar") : tr("固定顶栏", "Pin toolbar")}
              onClick={() => pushWindowOptions({ fsPinTopbar: !fsPinTopbar })}
            >
              <Pin size={15} />
            </button>
          )}

          {(tel?.mini_mode || miniMode) ? (
            <button
              data-testid="topbar-mini-exit-btn"
              className="topbar-icon-btn active"
              aria-label={tr("退出小窗模式，恢复标准窗口", "Exit mini mode")}
              onMouseEnter={(e) =>
                showTopbarTip(
                  e.currentTarget,
                  tr("退出小窗模式", "Exit Mini Mode"),
                  tr("恢复为标准远控窗口大小", "Restore standard remote window size")
                )
              }
              onMouseLeave={() => hideTopbarTip()}
              onClick={() => {
                hideTopbarTip(true);
                pushWindowOptions({ miniMode: false });
              }}
            >
              <Maximize2 size={15} />
            </button>
          ) : (
            <button
              data-testid="topbar-fullscreen-btn"
              className="topbar-icon-btn"
              aria-label={
                isFs
                  ? tr(`退出全屏 (${isMacClient ? "⌃⌘F" : "Ctrl+Alt+F"})`, `Exit Fullscreen (${isMacClient ? "⌃⌘F" : "Ctrl+Alt+F"})`)
                  : tr(`进入全屏 (${isMacClient ? "⌃⌘F" : "Ctrl+Alt+F"})`, `Enter Fullscreen (${isMacClient ? "⌃⌘F" : "Ctrl+Alt+F"})`)
              }
              onMouseEnter={(e) =>
                showTopbarTip(
                  e.currentTarget,
                  isFs ? tr("退出全屏", "Exit Fullscreen") : tr("进入全屏", "Enter Fullscreen"),
                  tr(`快捷键 ${isMacClient ? "⌃⌘F" : "Ctrl+Alt+F"}`, `Shortcut ${isMacClient ? "⌃⌘F" : "Ctrl+Alt+F"}`)
                )
              }
              onMouseLeave={() => hideTopbarTip()}
              onClick={() => {
                hideTopbarTip(true);
                invoke("toggle_fullscreen");
              }}
            >
              {isFs ? <Minimize2 size={15} /> : <Maximize2 size={15} />}
            </button>
          )}

          <button
            data-testid="topbar-cc-btn"
            aria-label={tr("控制中心", "Controls")}
            aria-expanded={menuOpen && !voicePicker}
            className={`topbar-cc-btn ${menuOpen && !voicePicker ? "open" : ""}`}
            onMouseEnter={() => hideTopbarTip(true)}
            onClick={() => {
              hideTopbarTip(true);
              setControlCenter(!menuOpen || voicePicker);
            }}
          >
            <SlidersHorizontal size={15} />
            <span className="topbar-cc-label">{tr("控制中心", "Controls")}</span>
          </button>

          {isFs && (
            <button
              data-testid="topbar-disconnect-btn"
              className="topbar-icon-btn"
              aria-label={tr("断开连接", "Disconnect")}
              onMouseEnter={(e) =>
                showTopbarTip(
                  e.currentTarget,
                  tr("断开连接", "Disconnect"),
                  tr("断开会话并恢复远端声音与显示状态", "End session and restore host audio & display")
                )
              }
              onMouseLeave={() => hideTopbarTip()}
              onClick={() => {
                hideTopbarTip(true);
                disconnect();
              }}
            >
              <X size={14} />
            </button>
          )}
        </div>
      </div>
  );

  return (
    <div className="stream-overlay-root" ref={overlayRef}>
      {/* Unified 38px Window Toolbar / Centered Floating Fullscreen Capsule */}
      {isFs ? (
        <div
          className={`fs-capsule-hitwrap ${
            fsCapsuleVisible ? "fs-shown" : "fs-hidden"
          }`}
          onMouseEnter={() => {
            fsCapsuleHoveredRef.current = true;
            syncFsTopbarHover(true);
          }}
          onMouseLeave={() => {
            fsCapsuleHoveredRef.current = false;
            // The native select popup can extend beyond the WebView.
            syncFsTopbarHover();
          }}
        >
          {topbarElement}
        </div>
      ) : (
        topbarElement
      )}

      {!menuOpen && hoveredTip && (
        <div
          className={`topbar-hover-tip ${hoveredTip.centered ? "centered" : ""}`}
          style={{
            top: `${hoveredTip.top}px`,
            left: hoveredTip.left !== undefined ? `${hoveredTip.left}px` : undefined,
            right: hoveredTip.right !== undefined ? `${hoveredTip.right}px` : undefined,
          }}
          role="tooltip"
        >
          <span className="topbar-hover-tip-title">{hoveredTip.label}</span>
          {hoveredTip.sub && (
            <span className="topbar-hover-tip-sub">{hoveredTip.sub}</span>
          )}
        </div>
      )}

      {/* Better-Route Recovery Upgrade Banner (shown when faster LAN/P2P/Direct becomes available) */}
      {!menuOpen && betterRouteOffer && (
        <div
          className="route-upgrade-wrap"
          onMouseEnter={() =>
            invoke("set_topbar_hover", { hovered: true }).catch(() => {})
          }
          onMouseLeave={() => syncFsTopbarHover()}
        >
          <div className="route-upgrade-banner">
            <div className="route-upgrade-info">
              <span className="route-upgrade-dot" />
              <div className="route-upgrade-copy">
                <span className="route-upgrade-title">
                  {tr("发现更快的线路：", "Faster Route Available: ")}
                  <strong>
                    {loc(betterRouteOffer.route_label)}
                    {betterRouteOffer.rtt_ms != null
                      ? ` · ${betterRouteOffer.rtt_ms} ms`
                      : ""}
                  </strong>
                </span>
                <span className="route-upgrade-sub">
                  {tr("当前", "Current")} {loc(betterRouteOffer.current_label)}
                  {betterRouteOffer.current_rtt_ms != null
                    ? ` ${betterRouteOffer.current_rtt_ms} ms`
                    : ""}
                </span>
              </div>
            </div>
            <div className="route-upgrade-actions">
              <button
                className="route-upgrade-btn primary"
                disabled={savingAutoSwitch || Boolean(switchingRoute)}
                onClick={() =>
                  handleSwitchRoute(
                    betterRouteOffer.route_kind,
                    betterRouteOffer.route_label
                  )
                }
              >
                <Zap size={11.5} />
                <span>{tr("立即切换", "Switch Now")}</span>
              </button>
              <button
                className="route-upgrade-btn"
                disabled={savingAutoSwitch || Boolean(switchingRoute)}
                title={tr("开启自动切换并立即切换", "Turn on auto-switch and switch now")}
                onClick={() => handleToggleAutoSwitch(true, betterRouteOffer)}
              >
                <span>{tr("自动切换", "Auto")}</span>
              </button>
              <button
                className="route-upgrade-close"
                title={tr("本次连接不再提示", "Dismiss for this session")}
                onClick={dismissBetterRouteOffer}
              >
                <X size={12.5} />
              </button>
            </div>
          </div>
        </div>
      )}

      {/* Control Center Dropdown Popover */}
      {menuOpen && (
        <div
          className="cc-backdrop"
          onClick={() => setControlCenter(false)}
        >
          <div
            className={`cc-menu-wrap ${isFs ? "fs-wrap" : ""}`}
            style={
              isFs && fsMenuRight != null ? { right: `${fsMenuRight}px` } : undefined
            }
            onClick={(e) => e.stopPropagation()}
          >
            {/* Smart Right-First / Left-Fallback Cascading Submenu */}
            {submenu === "network" && (
              <div
                className={`cc-submenu cc-submenu-wide cc-network side-${submenuSide}`}
                style={{ ["--sub-top" as string]: `${submenuTop}px` }}
                onMouseEnter={cancelHoverIntent}
                key="network"
              >
                <div className="cc-section-head-row">
                  <span className="cc-section-label" style={{ padding: 0 }}>
                    {tr("连接线路", "Route")}
                  </span>
                  <button
                    className="cc-inline-refresh"
                    disabled={probingRoutes}
                    onClick={() => refreshSessionRoutes(true)}
                  >
                    <RefreshCw
                      size={11}
                      className={probingRoutes ? "fd-spin" : ""}
                    />
                    <span>{probingRoutes ? tr("测速中", "Probing") : tr("测速", "Probe")}</span>
                  </button>
                </div>

                {sessionRoutes.length === 0 ? (
                  <div className="cc-route-empty">{tr("正在检测可用线路...", "Probing available routes...")}</div>
                ) : (
                  sessionRoutes.map((r) => {
                    const isCurrent =
                      activeRouteKind === r.kind &&
                      (r.kind !== "p2p_relay" ||
                        !activeRelayUrl ||
                        normalizeRelayUrl(r.relay_url) === activeRelayUrl);
                    const isBusy = switchingRoute === r.id || switchingRoute === r.kind;
                    return (
                      <button
                        key={r.id}
                        className={`cc-route-item ${isCurrent ? "active" : ""} ${
                          !r.available ? "disabled" : ""
                        }`}
                        disabled={!r.available || isCurrent || Boolean(switchingRoute)}
                        onClick={() => {
                          betterOfferRef.current = null;
                          setBetterRouteOffer(null);
                          setControlCenter(false);
                          handleSwitchRoute(r.kind, r.label, r.relay_url ?? null, r.id);
                        }}
                      >
                        <div className="cc-route-item-left">
                          <span
                            className={`fd-route-dot ${
                              !r.available
                                ? "off"
                                : r.link_mode === "relay"
                                ? "relay"
                                : "direct"
                            }`}
                          />
                          <div className="cc-route-copy">
                            <span className="cc-route-name">{loc(r.label)}</span>
                            <span className="cc-route-detail">{loc(r.detail)}</span>
                          </div>
                        </div>
                        <div className="cc-route-right">
                          <span className="fd-num cc-route-rtt">
                            {isBusy
                              ? tr("切换中", "Switching")
                              : !r.available
                              ? tr("不可用", "N/A")
                              : r.rtt_ms != null
                              ? `${r.rtt_ms} ms`
                              : tr("可用", "Ready")}
                          </span>
                          {isCurrent && <Check size={13.5} />}
                        </div>
                      </button>
                    );
                  })
                )}

                <div className="cc-divider" />
                <button
                  className="cc-item"
                  disabled={savingAutoSwitch || Boolean(switchingRoute)}
                  onClick={() => handleToggleAutoSwitch(!autoSwitchBetter)}
                >
                  <span>{tr("自动切换到更快线路", "Switch to Faster Routes")}</span>
                  {autoSwitchBetter && <Check size={13.5} />}
                </button>
                {tel &&
                  ((tel.fps_1pct_low ?? 0) > 0 ||
                    (tel.frame_time_p99_ms ?? 0) > 0 ||
                    (tel.nack_recovered ?? 0) > 0 ||
                    (tel.idr_count ?? 0) > 0) && (
                    <>
                      <div className="cc-divider" />
                      <div className="cc-smooth-stats" data-testid="cc-smooth-stats">
                        <span className="cc-smooth-chip">
                          <em>{tr("1% 低帧", "1% Low")}</em>
                          <strong className="fd-num">
                            {(tel.fps_1pct_low ?? 0) > 0
                              ? `${tel.fps_1pct_low!.toFixed(0)} fps`
                              : "—"}
                          </strong>
                        </span>
                        <span className="cc-smooth-chip">
                          <em>{tr("P99 帧时", "P99 Frame")}</em>
                          <strong className="fd-num">
                            {(tel.frame_time_p99_ms ?? 0) > 0
                              ? `${tel.frame_time_p99_ms!.toFixed(1)} ms`
                              : "—"}
                          </strong>
                        </span>
                        <span className="cc-smooth-chip">
                          <em>{tr("NACK 补包", "NACK Fixed")}</em>
                          <strong className="fd-num">{tel.nack_recovered ?? 0}</strong>
                        </span>
                        <span className="cc-smooth-chip">
                          <em>{tr("关键帧", "IDR")}</em>
                          <strong className="fd-num">{tel.idr_count ?? 0}</strong>
                        </span>
                      </div>
                    </>
                  )}
              </div>
            )}

            {submenu === "screen" && (
              <div
                className={`cc-submenu cc-submenu-wide side-${submenuSide}`}
                style={{ ["--sub-top" as string]: `${submenuTop}px` }}
                onMouseEnter={cancelHoverIntent}
                key="screen"
              >
                {showDisplayManager && (
                  <>
                    <div className="cc-section-head-row">
                      <span className="cc-section-label" style={{ padding: 0 }}>
                        {tr(`显示器（${remoteDisplays.length} 屏）`, `Displays (${remoteDisplays.length})`)}
                      </span>
                      {canVirtualDisplay &&
                        displayMode !== "super_screen" &&
                        remoteDisplays.length > 1 && (
                          <button
                            type="button"
                            className="cc-inline-refresh"
                            disabled={reconfiguring || Boolean(togglingDisplayId)}
                            title={tr("关闭其他屏幕，只保留一块虚拟屏", "Close other displays and keep one virtual display")}
                            onClick={() => {
                              applyStreamReconfigure({
                                displayModeVal: "super_screen",
                              });
                              setControlCenter(false);
                            }}
                          >
                            <span>{tr("单块虚拟屏", "One Virtual")}</span>
                          </button>
                        )}
                    </div>
                    {remoteDisplays.map((disp, idx) => {
                      const isAct = disp.id === activeDisplayId;
                      const isAuxOpen = openAuxSet.has(disp.id);
                      const dispTitle = loc(disp.name) || tr(`显示器 ${idx + 1}`, `Display ${idx + 1}`);
                      const canDisable = isWindowsHost && remoteDisplays.length > 1;
                      const isToggling = togglingDisplayId === disp.id;
                      return (
                        <div
                          key={disp.id}
                          className={`cc-disp-row ${isAct ? "active" : ""}`}
                        >
                          <button
                            className="cc-disp-main"
                            aria-current={isAct ? "true" : undefined}
                            disabled={
                              Boolean(switchingDisplayId) ||
                              Boolean(togglingDisplayId) ||
                              reconfiguring
                            }
                            onClick={() => {
                              if (!isAct) {
                                handleSwitchDisplay(disp.id);
                                setControlCenter(false);
                              }
                            }}
                          >
                            <div className="cc-route-copy">
                              <span className="cc-route-name">
                                {tr(`屏 ${idx + 1}`, `D${idx + 1}`)}
                                {disp.is_virtual && tr(" (虚拟)", " (Virtual)")} ·{" "}
                                {dispTitle}
                                {disp.is_primary ? tr(" (主)", " (Main)") : ""}
                              </span>
                              <span className="cc-route-detail fd-num">
                                {disp.width}×{disp.height}
                                {disp.fps ? ` @${disp.fps} Hz` : ""}
                                {isAct ? tr(" · 当前", " · Active") : ""}
                              </span>
                            </div>
                            {isAct && <Check size={13} />}
                          </button>
                          <div className="cc-disp-actions">
                            {remoteDisplays.length > 1 && (
                              <button
                                type="button"
                                className={`cc-disp-pop-btn ${isAuxOpen ? "open" : ""}`}
                                disabled={
                                  Boolean(openingAuxId) || Boolean(togglingDisplayId)
                                }
                                title={
                                  isAuxOpen
                                    ? tr("关闭该屏的独立窗口", "Close separate window")
                                    : tr("在新窗口同时打开此屏幕", "Open in new window")
                                }
                                onClick={() => {
                                  handleToggleAuxWindow(disp.id, dispTitle);
                                  setControlCenter(false);
                                }}
                              >
                                <AppWindow size={11.5} />
                                {!canDisable && (
                                  <span>{isAuxOpen ? tr("关窗", "Close") : tr("分窗", "Popout")}</span>
                                )}
                              </button>
                            )}
                            {canDisable && (
                              <button
                                type="button"
                                className="cc-disp-pop-btn danger"
                                disabled={Boolean(togglingDisplayId) || reconfiguring}
                                title={tr(`关闭显示器「${dispTitle}」`, `Disable display "${dispTitle}"`)}
                                onClick={() =>
                                  handleSetDisplayEnabled(disp.id, false, dispTitle)
                                }
                              >
                                <Power size={11} />
                                <span>{isToggling ? "..." : tr("关闭", "Off")}</span>
                              </button>
                            )}
                          </div>
                        </div>
                      );
                    })}
                    {isWindowsHost &&
                      displayMode !== "super_screen" &&
                      inactiveDisplays.length > 0 && (
                        <>
                          <div className="cc-disp-subhead">
                            {tr(`已关闭（${inactiveDisplays.length}）`, `Disabled (${inactiveDisplays.length})`)}
                          </div>
                          {inactiveDisplays.map((disp, idx) => {
                            const dispTitle = loc(disp.name) || tr(`显示器 ${idx + 1}`, `Display ${idx + 1}`);
                            const isToggling = togglingDisplayId === disp.id;
                            return (
                              <div
                                key={disp.id}
                                className="cc-disp-row inactive"
                              >
                                <div className="cc-disp-main static">
                                  <div className="cc-route-copy">
                                    <span className="cc-route-name">
                                      {dispTitle}
                                    </span>
                                    <span className="cc-route-detail">
                                      {disp.is_virtual
                                        ? tr("外部虚拟屏 · 已关闭", "External virtual display · Off")
                                        : tr("已关闭", "Disabled")}
                                    </span>
                                  </div>
                                </div>
                                <div className="cc-disp-actions">
                                  <button
                                    type="button"
                                    className="cc-disp-pop-btn enable"
                                    disabled={
                                      Boolean(togglingDisplayId) || reconfiguring
                                    }
                                    title={tr(`重新开启显示器「${dispTitle}」`, `Re-enable display "${dispTitle}"`)}
                                    onClick={() =>
                                      handleSetDisplayEnabled(disp.id, true, dispTitle)
                                    }
                                  >
                                    <Power size={11} />
                                    <span>{isToggling ? "..." : tr("开启", "On")}</span>
                                  </button>
                                </div>
                              </div>
                            );
                          })}
                        </>
                      )}
                    <div className="cc-divider" />
                  </>
                )}

                {canVirtualDisplay && (
                  <>
                    <div className="cc-section-label">{tr("显示模式", "Display Mode")}</div>
                    <button
                      className={`cc-route-item ${
                        displayMode === "super_screen" ? "active" : ""
                      }`}
                      disabled={reconfiguring}
                      onClick={() => {
                        if (displayMode !== "super_screen") {
                          applyStreamReconfigure({ displayModeVal: "super_screen" });
                        }
                        setControlCenter(false);
                      }}
                    >
                      <div className="cc-route-copy">
                        <span className="fd-tip-title"><span className="cc-route-name">{tr("虚拟屏", "Virtual Display")}</span><HelpTip inline label={tr("虚拟屏说明", "Virtual display help")}>{tr("在远端新增一块屏幕，物理屏熄灭", "Adds a display on the host; its monitors turn off")}</HelpTip></span>
                      </div>
                      {displayMode === "super_screen" && <Check size={13.5} />}
                    </button>

                    <button
                      className={`cc-route-item ${isPhysicalMode ? "active" : ""}`}
                      disabled={reconfiguring}
                      onClick={() => {
                        if (!isPhysicalMode) {
                          applyStreamReconfigure({
                            displayModeVal: "physical_privacy",
                          });
                        }
                        setControlCenter(false);
                      }}
                    >
                      <div className="cc-route-copy">
                        <span className="fd-tip-title"><span className="cc-route-name">{tr("物理屏", "Physical Display")}</span><HelpTip inline label={tr("物理屏说明", "Physical display help")}>{tr("使用远端现有屏幕，可开启防窥", "Uses the host's monitors; privacy screen available")}</HelpTip></span>
                      </div>
                      {isPhysicalMode && <Check size={13.5} />}
                    </button>

                    <button
                      type="button"
                      className="cc-more-toggle"
                      onClick={() => setMoreModesOpen((v) => !v)}
                    >
                      <span>{tr("更多模式", "More Modes")}</span>
                      <ChevronDown
                        size={12.5}
                        className={`cc-more-chev ${moreModesOpen ? "open" : ""}`}
                      />
                    </button>
                    <div className={`cc-collapse ${moreModesOpen ? "" : "closed"}`}>
                      <div className="cc-collapse-inner">
                        <button
                          className={`cc-route-item ${
                            displayMode === "virtual_extended" ? "active" : ""
                          }`}
                          disabled={reconfiguring}
                          onClick={() => {
                            if (displayMode !== "virtual_extended") {
                              applyStreamReconfigure({
                                displayModeVal: "virtual_extended",
                              });
                            }
                            setControlCenter(false);
                          }}
                        >
                          <div className="cc-route-copy">
                            <span className="fd-tip-title"><span className="cc-route-name">{tr("虚拟扩展屏", "Extended Virtual")}</span><HelpTip inline label={tr("虚拟扩展屏说明", "Extended virtual help")}>{tr("物理屏保持点亮，另加一块虚拟屏", "Monitors stay on; adds a virtual display")}</HelpTip></span>
                          </div>
                          {displayMode === "virtual_extended" && <Check size={13.5} />}
                        </button>
                      </div>
                    </div>
                    <div className="cc-divider" />
                  </>
                )}

                <div className="cc-section-label">{tr("远端分辨率", "Remote Resolution")}</div>
                <button
                  className={`cc-item ${resKey === "match" ? "active" : ""}`}
                  disabled={reconfiguring}
                  onClick={() => {
                    applyStreamReconfigure({ res: "match" });
                    setControlCenter(false);
                  }}
                >
                  <span>
                    {tr("匹配本机", "Match Client")}{" "}
                    <span className="fd-num" style={{ fontSize: "var(--fs-xs)", color: "var(--text-3)" }}>
                      {screenPx[0]}×{screenPx[1]}
                    </span>
                  </span>
                  {resKey === "match" && <Check size={13.5} />}
                </button>
                <div className="cc-res-grid">
                  {[
                    ["3840x2160", "4K", "3840×2160"],
                    ["2560x1600", "16:10", "2560×1600"],
                    ["2560x1440", "2K", "2560×1440"],
                    ["1920x1080", "1080P", "1920×1080"],
                  ].map(([val, shortLbl, dims]) => (
                    <button
                      key={val}
                      type="button"
                      className={`cc-res-tile ${resKey === val ? "active" : ""}`}
                      disabled={reconfiguring}
                      onClick={() => {
                        applyStreamReconfigure({ res: val });
                        setControlCenter(false);
                      }}
                    >
                      <span className="cc-res-title">{shortLbl}</span>
                      <span className="cc-res-dims fd-num">{dims}</span>
                    </button>
                  ))}
                </div>

                {isWindowsHost && (
                  <>
                    <div className="cc-divider" />
                    <div className="cc-section-label">{tr("系统缩放 (DPI)", "System Scale (DPI)")}</div>
                    <div className="cc-lg-wrap">
                      <LiquidTabs
                        size="xs"
                        fullWidth
                        className="cc-lg-tabs fd-num"
                        ariaLabel={tr("Windows DPI 缩放", "Windows DPI Scale")}
                        activeId={String(dpiPct)}
                        items={scalePills.map((pct) => ({
                          id: String(pct),
                          label: `${pct}%`,
                        }))}
                        onSelect={(id) => applyRemoteDpi(Number(id))}
                      />
                    </div>
                  </>
                )}
              </div>
            )}

            {submenu === "quality" && (
              <div
                className={`cc-submenu side-${submenuSide}`}
                style={{ ["--sub-top" as string]: `${submenuTop}px` }}
                onMouseEnter={cancelHoverIntent}
                key="quality"
              >
                <div className="cc-section-label">{tr("色彩采样", "Chroma Subsampling")}</div>
                <button
                  className="cc-item"
                  onClick={() =>
                    applyStreamReconfigure({
                      chroma: true,
                      chromaProfileVal: composeOrbChromaProfile(true, activeBitDepth),
                    })
                  }
                >
                  <span>4:4:4</span>
                  {chroma444 && <Check size={13.5} />}
                </button>
                <button
                  className="cc-item"
                  onClick={() =>
                    applyStreamReconfigure({
                      chroma: false,
                      chromaProfileVal: composeOrbChromaProfile(false, activeBitDepth),
                    })
                  }
                >
                  <span>4:2:0</span>
                  {!chroma444 && <Check size={13.5} />}
                </button>

                <div className="cc-section-label">{tr("色深", "Bit Depth")}</div>
                <div className="cc-lg-wrap">
                  <LiquidTabs
                    size="xs"
                    fullWidth
                    className="cc-lg-tabs"
                    ariaLabel={tr("色深", "Bit Depth")}
                    activeId={activeBitDepth}
                    items={[
                      { id: "auto", label: tr("自动", "Auto"), disabled: reconfiguring },
                      { id: "10", label: "10-bit", disabled: reconfiguring },
                      { id: "8", label: "8-bit", disabled: reconfiguring },
                    ]}
                    onSelect={(id) =>
                      applyStreamReconfigure({
                        chroma: chroma444,
                        chromaProfileVal: composeOrbChromaProfile(
                          chroma444,
                          id as "auto" | "10" | "8"
                        ),
                      })
                    }
                  />
                </div>

                <div className="cc-divider" />
                <div className="cc-section-label">{tr("刷新率 (Hz)", "Refresh Rate (Hz)")}</div>
                <div className="cc-lg-wrap">
                  <LiquidTabs
                    size="xs"
                    fullWidth
                    className="cc-lg-tabs fd-num"
                    ariaLabel={tr("刷新率", "Refresh Rate")}
                    activeId={String(fps)}
                    items={[30, 60, 90, 120, 144].map((hz) => ({
                      id: String(hz),
                      label: `${hz}`,
                      title: `${hz} Hz`,
                      disabled: reconfiguring,
                    }))}
                    onSelect={(id) => applyStreamReconfigure({ fpsVal: Number(id) })}
                  />
                </div>

                <div className="cc-divider" />
                <div className="cc-section-label">{tr("码率上限", "Max Bitrate")}</div>
                <div className="cc-bitrate-grid fd-num">
                  {[
                    { id: 0, label: tr("自动", "Auto") },
                    { id: 20000, label: "20M" },
                    { id: 40000, label: "40M" },
                    { id: 60000, label: "60M" },
                    { id: 80000, label: "80M" },
                    { id: 120000, label: "120M" },
                    { id: 160000, label: "160M" },
                    { id: 200000, label: "200M" },
                  ].map((opt) => (
                    <button
                      key={opt.id}
                      type="button"
                      disabled={reconfiguring}
                      className={`cc-bitrate-pill ${
                        bitrateKbps === opt.id ? "active" : ""
                      }`}
                      onClick={() =>
                        applyStreamReconfigure({ bitrateVal: opt.id })
                      }
                    >
                      {opt.label}
                    </button>
                  ))}
                </div>

                <div className="cc-divider" />
                <button
                  type="button"
                  className="cc-more-toggle cc-pro-toggle"
                  aria-expanded={proCodecOpen}
                  onClick={() => {
                    const next = !proCodecOpen;
                    setProCodecOpen(next);
                    if (next) {
                      setSubmenuTop((t) => Math.min(t, 24));
                    }
                  }}
                >
                  <span>{tr("高级编解码", "Advanced Codec")}</span>
                  <span className="cc-pro-toggle-right">
                    <span className="cc-pro-tag">{proCodecTag}</span>
                    <ChevronDown
                      size={12.5}
                      className={`cc-more-chev ${proCodecOpen ? "open" : ""}`}
                    />
                  </span>
                </button>

                <div className={`cc-collapse ${proCodecOpen ? "" : "closed"}`}>
                  <div className="cc-collapse-inner">
                    <div className="cc-pro-panel">
                      <div className="cc-pro-block">
                        <span className="cc-pro-label">{tr("丢包恢复 (FEC)", "Loss Recovery (FEC)")}</span>
                        <LiquidTabs
                          size="xs"
                          fullWidth
                          className="cc-lg-tabs"
                          ariaLabel={tr("丢包恢复 (FEC)", "Loss Recovery (FEC)")}
                          activeId={String(fecGroupSize)}
                          items={[
                            { id: "0", label: tr("关闭", "Off"), disabled: reconfiguring },
                            { id: "8", label: tr("轻度", "Light"), disabled: reconfiguring },
                            { id: "4", label: tr("均衡", "Bal"), disabled: reconfiguring },
                            { id: "2", label: tr("强", "Strong"), disabled: reconfiguring },
                          ]}
                          onSelect={(id) =>
                            applyStreamReconfigure({ fecGroupSizeVal: Number(id) })
                          }
                        />
                      </div>

                      <div className="cc-pro-row">
                        <span className="cc-pro-label">{tr("静止降帧 (VFR)", "Idle VFR")}</span>
                        <button
                          type="button"
                          className={`fd-switch cc-mini-switch ${
                            vfrEnabled ? "on" : ""
                          }`}
                          disabled={reconfiguring}
                          onClick={() =>
                            applyStreamReconfigure({ vfrEnabledVal: !vfrEnabled })
                          }
                        />
                      </div>

                      <div className="cc-pro-block">
                        <span className="cc-pro-label">{tr("视频编码", "Video Codec")}</span>
                        <LiquidTabs
                          size="xs"
                          fullWidth
                          className="cc-lg-tabs"
                          ariaLabel={tr("视频编码", "Video Codec")}
                          activeId={preferredCodec}
                          items={[
                            { id: "auto", label: tr("自动", "Auto"), disabled: reconfiguring },
                            { id: "hevc", label: "HEVC", disabled: reconfiguring },
                            { id: "h264", label: "H.264", disabled: reconfiguring },
                            { id: "av1", label: "AV1", disabled: reconfiguring },
                          ]}
                          onSelect={(id) =>
                            applyStreamReconfigure({ preferredCodecVal: id })
                          }
                        />
                      </div>

                      <div className="cc-pro-row">
                        <span className="cc-pro-label">{tr("色彩范围", "Color Range")}</span>
                        <LiquidTabs
                          size="xs"
                          className="cc-lg-tabs"
                          ariaLabel={tr("色彩范围", "Color Range")}
                          activeId={colorFullRange ? "full" : "limited"}
                          items={[
                            { id: "full", label: tr("全范围", "Full"), disabled: reconfiguring },
                            { id: "limited", label: tr("标准", "Limited"), disabled: reconfiguring },
                          ]}
                          onSelect={(id) =>
                            applyStreamReconfigure({
                              colorFullRangeVal: id === "full",
                            })
                          }
                        />
                      </div>
                    </div>
                  </div>
                </div>
              </div>
            )}

            {submenu === "filter" && (
              <div
                className={`cc-submenu side-${submenuSide}`}
                style={{ ["--sub-top" as string]: `${submenuTop}px` }}
                onMouseEnter={cancelHoverIntent}
                key="filter"
              >
                <div className="cc-section-head-row">
                  <span className="fd-tip-title"><span className="cc-section-label" style={{ padding: 0 }}>
                    {tr("画面滤镜", "Display Filter")}
                  </span>
                  <HelpTip label={tr("滤镜说明", "Filter help")}>{tr(FILTER_SCOPE.zh, FILTER_SCOPE.en)}</HelpTip></span>
                  {filterMode > 0 && (
                    <button
                      type="button"
                      className="cc-inline-refresh"
                      onClick={() => handleSelectFilter(0)}
                    >
                      <span>{tr("恢复原画", "Reset")}</span>
                    </button>
                  )}
                </div>
                {DISPLAY_FILTERS.map((preset) => {
                  const active = filterMode === preset.id;
                  return (
                    <button key={preset.id}
                      type="button"
                      className={`cc-item cc-item-multi cc-filter-item ${
                        active ? "active" : ""
                      }`}
                      onClick={() => handleSelectFilter(preset.id)}
                    >
                      <div className="cc-item-stack">
                        <span className="fd-tip-title"><span>{isEn ? preset.en : preset.zh}</span>{preset.id !== 0 && <HelpTip inline label={tr(`${preset.zh}说明`, `${preset.en} help`)}>{isEn ? preset.subEn : preset.subZh}</HelpTip>}</span>
                      </div>
                      {active && <Check size={13.5} />}
                    </button>
                  );
                })}
                {filterMode !== 0 && (
                  <>
                    <div className="cc-divider" />
                    <div className="cc-slider-row">
                      <div className="cc-slider-head">{tr("强度", "Strength")}</div>
                      <LiquidTabs
                        size="xs"
                        fullWidth
                        className="cc-lg-tabs fd-num"
                        ariaLabel={tr("滤镜强度", "Filter Intensity")}
                        activeId={String(filterStrength)}
                        items={FILTER_STRENGTH_STOPS.map((pct) => ({
                          id: String(pct),
                          label: `${pct}%`,
                        }))}
                        onSelect={(id) => handleFilterStrengthChange(Number(id))}
                      />
                    </div>
                  </>
                )}
              </div>
            )}

            {submenu === "window" && (
              <div
                className={`cc-submenu side-${submenuSide}`}
                style={{ ["--sub-top" as string]: `${submenuTop}px` }}
                onMouseEnter={cancelHoverIntent}
                key="window"
              >
                <div className="cc-section-label">{tr("画面比例", "Aspect Scaling")}</div>
                <div className="cc-lg-wrap">
                  <LiquidTabs
                    size="sm"
                    fullWidth
                    className="cc-lg-tabs"
                    ariaLabel={tr("画面比例", "Aspect Scaling")}
                    activeId={scaleMode}
                    items={[
                      { id: "fit", label: tr("适应", "Fit"), title: tr("等比完整适应窗口", "Fit proportionally inside window") },
                      { id: "actual", label: tr("原比例", "1:1"), title: tr("1:1 原始像素不缩放", "1:1 native pixel mapping") },
                      { id: "fill", label: tr("铺满", "Fill"), title: tr("铺满窗口裁剪黑边", "Fill window cropping bars") },
                    ]}
                    onSelect={(id) =>
                      pushWindowOptions({ scaleMode: id as ScaleMode })
                    }
                  />
                </div>

                <div className="cc-divider" />
                <div className="cc-section-label">{tr("窗口行为", "Window Behavior")}</div>
                <button
                  className="cc-item"
                  onClick={() =>
                    pushWindowOptions({ fsPinTopbar: !fsPinTopbar })
                  }
                >
                  <span>{tr("全屏时固定顶栏", "Pin Toolbar in Full Screen")}</span>
                  {fsPinTopbar && <Check size={13.5} />}
                </button>
                <button
                  className="cc-item"
                  onClick={() =>
                    pushWindowOptions({ alwaysOnTop: !alwaysOnTop })
                  }
                >
                  <span>{tr("窗口置顶", "Always on Top")}</span>
                  {alwaysOnTop && <Check size={13.5} />}
                </button>
                <button
                  className="cc-item"
                  onClick={() => pushWindowOptions({ miniMode: !miniMode })}
                >
                  <span>{tr("小窗模式", "Mini Window")}</span>
                  {miniMode && <Check size={13.5} />}
                </button>
                {isMacClient && (
                  <>
                    <button
                      className="cc-item"
                      onClick={toggleShowHud}
                    >
                      <span>{tr("性能浮窗 (HUD)", "Stats Overlay (HUD)")}</span>
                      {showHud && <Check size={13.5} />}
                    </button>
                    <div className={`cc-slider-row ${showHud ? "" : "dimmed"}`}>
                      <div className="cc-slider-head">
                        <span>{tr("浮窗透明度", "HUD Opacity")}</span>
                        <span className="cc-slider-val">{hudOpacity}%</span>
                      </div>
                      <LiquidTabs
                        size="xs"
                        fullWidth
                        className="cc-lg-tabs fd-num"
                        ariaLabel={tr("浮窗透明度", "HUD Opacity")}
                        activeId={String(hudOpacity)}
                        items={HUD_OPACITY_STOPS.map((pct) => ({
                          id: String(pct),
                          label: `${pct}%`,
                        }))}
                        onSelect={(id) => handleHudOpacityChange(Number(id))}
                      />
                    </div>
                  </>
                )}
              </div>
            )}

            {submenu === "audio" && (
              <div
                className={`cc-submenu side-${submenuSide}`}
                style={{ ["--sub-top" as string]: `${submenuTop}px` }}
                onMouseEnter={cancelHoverIntent}
                key="audio"
              >
                <button
                  className="cc-item cc-item-multi"
                  data-testid="cc-audio-local-item"
                  onClick={() => pushStreamOptions({ audioMuted: !muted })}
                >
                  <div className="cc-item-stack">
                    <span className="fd-tip-title"><span>{tr("本机播放静音", "Mute Local Playback")}</span><HelpTip inline label={tr("本机静音说明", "Local mute help")}>{tr("仅静音当前设备声音", "Silence audio on this device")}</HelpTip></span>
                  </div>
                  {muted && <Check size={13.5} />}
                </button>
                <button
                  className="cc-item cc-item-multi"
                  data-testid="cc-audio-host-item"
                  onClick={() => pushWindowOptions({ hostMuted: !hostMuted })}
                >
                  <div className="cc-item-stack">
                    <span className="fd-tip-title"><span>{tr("远端物理扬声器静音", "Mute Remote Speakers")}</span><HelpTip inline label={tr("远端静音说明", "Remote mute help")}>{tr("静音被控端外放，断开自动恢复", "Silence host speakers; restored on disconnect")}</HelpTip></span>
                  </div>
                  {hostMuted && <Check size={13.5} />}
                </button>
              </div>
            )}

            {submenu === "security" && (
              <div
                className={`cc-submenu side-${submenuSide}`}
                style={{ ["--sub-top" as string]: `${submenuTop}px` }}
                onMouseEnter={cancelHoverIntent}
                key="security"
              >
                {canPrivacyScreen && (
                  <button
                    className={`cc-item ${isSuperMode ? "steady" : ""}`}
                    title={
                      isSuperMode
                        ? tr("虚拟屏模式下物理屏已熄灭", "Host monitors are already off in Virtual Display mode")
                        : isPhysicalMode
                        ? tr("开关防窥", "Toggle privacy screen")
                        : undefined
                    }
                    onClick={() => {
                      if (isSuperMode) {
                        return;
                      }
                      if (isPhysicalMode) {
                        applyStreamReconfigure({
                          displayModeVal:
                            displayMode === "physical_privacy"
                              ? "physical"
                              : "physical_privacy",
                        });
                        return;
                      }
                      if (isVirtualExtMode) {
                        applyStreamReconfigure({ displayModeVal: "super_screen" });
                        return;
                      }
                      pushStreamOptions({ privacyScreen: !privacyScreen });
                    }}
                  >
                    <span>
                      {isSuperMode
                        ? tr("防窥（虚拟屏下常开）", "Privacy Screen (always on)")
                        : isPhysicalMode
                        ? tr("防窥", "Privacy Screen")
                        : isVirtualExtMode
                        ? tr("防窥（切换到虚拟屏）", "Privacy Screen (switches to Virtual)")
                        : tr("防窥", "Privacy Screen")}
                    </span>
                    {shieldLit && <Check size={13.5} />}
                  </button>
                )}
                <button
                  className="cc-item"
                  onClick={() => pushWindowOptions({ autoLock: !autoLock })}
                >
                  <span>{tr("断开自动锁屏", "Lock on Disconnect")}</span>
                  {autoLock && <Check size={13.5} />}
                </button>
                <button
                  className="cc-item"
                  onClick={() => pushWindowOptions({ readOnly: !readOnly })}
                >
                  <span>{tr("只读模式", "View Only Mode")}</span>
                  {readOnly && <Check size={13.5} />}
                </button>
              </div>
            )}

            {submenu === "peripheral" && (
              <div
                className={`cc-submenu side-${submenuSide}`}
                style={{ ["--sub-top" as string]: `${submenuTop}px` }}
                onMouseEnter={cancelHoverIntent}
                key="peripheral"
              >
                <div className="cc-section-label">{tr("鼠标模式", "Mouse Mode")}</div>
                <button
                  className="cc-item"
                  onClick={() =>
                    pushStreamOptions({ mouseMode: "free_absolute" })
                  }
                >
                  <span>{tr("绝对坐标", "Absolute")}</span>
                  {mouseMode === "free_absolute" && <Check size={13.5} />}
                </button>
                <button
                  className="cc-item"
                  onClick={() =>
                    pushStreamOptions({ mouseMode: "locked_relative" })
                  }
                >
                  <span>{tr("相对移动（3D 游戏）", "Relative (3D games)")}</span>
                  {mouseMode === "locked_relative" && <Check size={13.5} />}
                </button>
                <button
                  className="cc-item"
                  onClick={() =>
                    pushStreamOptions({ hideLocalCursor: !hideLocalCursor })
                  }
                >
                  <span>{tr("隐藏本机指针", "Hide Local Cursor")}</span>
                  {hideLocalCursor && <Check size={13.5} />}
                </button>

                <div className="cc-divider" />
                <div className="cc-section-label">{tr("快捷键映射", "Key Mapping")}</div>
                <button
                  className="cc-item"
                  onClick={() =>
                    pushStreamOptions({ keymapMode: "office_smart" })
                  }
                >
                  <span>{tr("互换 Cmd/Ctrl", "Swap Cmd/Ctrl")}</span>
                  {keymapMode === "office_smart" && <Check size={13.5} />}
                </button>
                <button
                  className="cc-item"
                  onClick={() =>
                    pushStreamOptions({ keymapMode: "passthrough" })
                  }
                >
                  <span>{tr("物理键位直通", "Raw Key Passthrough")}</span>
                  {keymapMode === "passthrough" && <Check size={13.5} />}
                </button>
                {canSpeak && isWindowsHost && (
                  <>
                    <div className="cc-divider" />
                    <div className="cc-section-label">{tr("语音与 AI", "Voice & AI")}</div>
                    <button type="button" className="cc-item" data-testid="agent-text-paste"
                      aria-pressed={pasteLongText}
                      onClick={async () => {
                        try {
                          const enabled = await invoke<boolean>("windows_text_paste", { enabled: !pasteLongText });
                          setPasteLongText(enabled);
                          flashNotice(enabled
                            ? tr("已开启，文字可能进入剪贴板历史", "Enabled. Text may enter clipboard history.")
                            : tr("已切换到逐字输入", "Direct typing enabled"));
                        } catch {
                          flashNotice(tr("无法保存输入偏好", "Could not save input preference"));
                        }
                      }}>
                      <span className="fd-tip-title"><span>{tr("用剪贴板粘贴长文本", "Paste long text via clipboard")}</span><HelpTip inline label={tr("粘贴说明", "Paste help")}>{tr("临时使用 Windows 剪贴板，内容可能进入剪贴板历史", "Temporarily uses the Windows clipboard. Text may enter clipboard history.")}</HelpTip></span>
                      {pasteLongText && <Check size={13.5} />}
                    </button>
                  </>
                )}
              </div>
            )}

            {submenu === "tools" && (
              <div
                className={`cc-submenu side-${submenuSide}`}
                style={{ ["--sub-top" as string]: `${submenuTop}px` }}
                onMouseEnter={cancelHoverIntent}
                key="tools"
              >
                {isMacClient && isCoreEngine && agent.available && (
                  <button type="button" className="cc-item" data-testid="agent-menu" aria-pressed={agent.allowed}
                    onClick={() => {
                      if (agent.allowed) void changeAgent("forbid");
                      else {
                        cancelHoverIntent();
                        setSubmenu(null);
                        setAgentPicker(true);
                      }
                    }}>
                    <span className="cc-item-left">
                      <Bot size={14.5} strokeWidth={1.7} />
                      <span>{tr("允许 AI 使用", "Allow AI")}</span>
                    </span>
                    {agent.allowed && <Check size={13.5} />}
                  </button>
                )}
                {isWindowsHost && (
                  <button
                    className="cc-item"
                    onClick={async () => {
                      setControlCenter(false);
                      try {
                        const msg = await invoke<string>("unlock_remote_desktop", {});
                        flashNotice(tr(`已解锁：${msg}`, `Unlocked: ${loc(msg)}`));
                      } catch (e) {
                        flashNotice(tr(`解锁失败：${String(e)}`, `Unlock failed: ${String(e)}`));
                      }
                    }}
                  >
                    <span className="cc-item-left">
                      <KeyRound size={13.5} />
                      <span>{tr("自动解锁", "Auto-Unlock")}</span>
                    </span>
                  </button>
                )}
                {isWindowsHost && (
                  <button
                    className="cc-item"
                    onClick={async () => {
                      await invoke("send_special_combo", { combo: "cad" });
                      setControlCenter(false);
                      flashNotice(tr("已发送 Ctrl+Alt+Del", "Sent Ctrl+Alt+Del"));
                    }}
                  >
                    <span className="cc-item-left">
                      <Shield size={13.5} />
                      <span>{tr("发送 Ctrl+Alt+Del", "Send Ctrl+Alt+Del")}</span>
                    </span>
                  </button>
                )}
                <button
                  className="cc-item"
                  onClick={async () => {
                    await invoke("send_special_combo", { combo: "taskmgr" });
                    setControlCenter(false);
                    flashNotice(
                      isWindowsHost
                        ? tr("已打开任务管理器", "Opened Task Manager")
                        : tr("已打开活动监视器", "Opened Activity Monitor")
                    );
                  }}
                >
                  <span className="cc-item-left">
                    <SlidersHorizontal size={13.5} />
                    <span>{isWindowsHost ? tr("任务管理器", "Task Manager") : tr("活动监视器", "Activity Monitor")}</span>
                  </span>
                </button>
                {isWindowsHost && (
                  <button
                    className="cc-item"
                    onClick={async () => {
                      await invoke("send_special_combo", { combo: "show_desktop" });
                      setControlCenter(false);
                    }}
                  >
                    <span className="cc-item-left">
                      <Monitor size={13.5} />
                      <span>{tr("返回桌面 (Win+D)", "Show Desktop (Win+D)")}</span>
                    </span>
                  </button>
                )}
                <div className="cc-divider" />
                <button
                  className="cc-item"
                  onClick={async () => {
                    setControlCenter(false);
                    try {
                      const path = await invoke<string>("capture_remote_screenshot");
                      flashNotice(
                        tr(
                          `已截屏并复制：${path.split(/[/\\]/).pop()}`,
                          `Captured: ${path.split(/[/\\]/).pop()}`
                        )
                      );
                    } catch (e) {
                      flashNotice(tr(`截屏失败: ${String(e)}`, `Capture failed: ${String(e)}`));
                    }
                  }}
                >
                  <span className="cc-item-left">
                    <Camera size={13.5} />
                    <span>{tr("截屏到桌面", "Capture Screenshot")}</span>
                  </span>
                </button>
                <button
                  className="cc-item"
                  onClick={async () => {
                    await invoke("send_special_combo", { combo: "lock" });
                    setControlCenter(false);
                    flashNotice(tr("已锁定远端系统", "Locked remote host"));
                  }}
                >
                  <span className="cc-item-left">
                    <Lock size={13.5} />
                    <span>{tr("锁定远端", "Lock Remote")}</span>
                  </span>
                </button>
              </div>
            )}

            {agentPicker ? (
              <div className="cc-menu cc-voice-picker" role="dialog" aria-label={tr("允许 AI 使用", "Allow AI")} ref={menuRef}>
                <button type="button" data-testid="agent-allow" onClick={() => void changeAgent("allow")}>
                  <Bot size={17} />
                  <span>
                    <span className="fd-tip-title"><strong>{tr("一直允许 AI 使用这台电脑", "Always let AI use this computer")}</strong><HelpTip inline label={tr("AI 授权说明", "AI access help")}>{tr("允许一次，一直有效。这台 Mac 上的 AI 应用可以随时连接它、查看画面、操作键鼠、运行命令、传文件，这些内容可能发给 AI 服务商。可在设置里关闭。", "Stays on until you turn it off in Settings. AI apps on this Mac can connect to it, see its screen, use its mouse and keyboard, run commands and copy files at any time. What it sees may go to the AI provider.")}</HelpTip></span>
                  </span>
                </button>
                <div className="cc-divider" />
                <button type="button" onClick={() => setControlCenter(false)}>
                  <X size={17} /><strong>{tr("取消", "Cancel")}</strong>
                </button>
              </div>
            ) : voicePicker ? (
              <div className="cc-menu cc-voice-picker" role="dialog" aria-label={tr("语音控制", "Voice control")} ref={menuRef}>
                <button type="button" data-testid="voice-cloud" onClick={() => startVoice(true)}>
                  <Cloud size={17} />
                  <span>
                    <span className="fd-tip-title"><strong>{tr("开启云端原声（OpenAI 计费）", "Start cloud voice (billed by OpenAI)")}</strong><HelpTip inline label={tr("云端语音说明", "Cloud voice help")}>{tr("麦克风声音和说话时的远端画面会发给 OpenAI，按用量计费。", "Send microphone audio and remote screenshots when speaking to OpenAI. API charges apply.")}</HelpTip></span>
                  </span>
                </button>
                <div className="cc-divider" />
                <button type="button" data-testid="voice-on-device" onClick={() => startVoice(false)}>
                  <Laptop size={17} />
                  <span>
                    <span className="fd-tip-title"><strong>{tr("本机语音", "On-device voice")}</strong><HelpTip inline label={tr("本机语音说明", "On-device voice help")}>{tr("在 Mac 上识别指令和画面文字", "Recognize commands and labels on this Mac.")}</HelpTip></span>
                  </span>
                </button>
              </div>
            ) : (
            <div className="cc-menu" ref={menuRef} onMouseLeave={cancelHoverIntent}>
              <button
                className={`cc-item cc-branch ${submenu === "network" ? "active" : ""}`}
                onMouseEnter={(e) =>
                  scheduleSubmenuAt("network", e.currentTarget, () => {
                    refreshSessionRoutes(false);
                  })
                }
                onClick={(e) => {
                  openSubmenuAt("network", e.currentTarget);
                  refreshSessionRoutes(false);
                }}
              >
                <span className="cc-item-left">
                  <Network size={14.5} strokeWidth={1.7} />
                  <span>{tr("连接线路", "Route")}</span>
                </span>
                <span className="cc-item-right">
                  <span className={`cc-mini-tag ${isRelayLink ? "relay" : ""}`}>
                    {topbarRouteBadge}
                  </span>
                  <ChevronRight size={14} color="var(--text-3)" />
                </span>
              </button>

              <button
                className={`cc-item cc-branch ${submenu === "screen" ? "active" : ""}`}
                onMouseEnter={(e) => scheduleSubmenuAt("screen", e.currentTarget)}
                onClick={(e) => openSubmenuAt("screen", e.currentTarget)}
              >
                <span className="cc-item-left">
                  <Monitor size={14.5} strokeWidth={1.7} />
                  <span>
                    {canVirtualDisplay
                      ? tr("显示与分辨率", "Display")
                      : isWindowsHost
                      ? tr(`分辨率与缩放 (${dpiPct}%)`, `Res & Scale (${dpiPct}%)`)
                      : tr("分辨率与显示", "Display & Res")}
                  </span>
                </span>
                <span className="cc-item-right">
                  {canVirtualDisplay && (
                    <span className="cc-mini-tag">{screenLabel}</span>
                  )}
                  <ChevronRight size={14} color="var(--text-3)" />
                </span>
              </button>

              <button
                className={`cc-item cc-branch ${submenu === "quality" ? "active" : ""}`}
                onMouseEnter={(e) => scheduleSubmenuAt("quality", e.currentTarget)}
                onClick={(e) => openSubmenuAt("quality", e.currentTarget)}
              >
                <span className="cc-item-left">
                  <Image size={14.5} strokeWidth={1.7} />
                  <span>{tr("画质与编码", "Quality & Codec")}</span>
                </span>
                <ChevronRight size={14} color="var(--text-3)" />
              </button>

              <button
                className={`cc-item cc-branch ${submenu === "filter" ? "active" : ""}`}
                onMouseEnter={(e) => scheduleSubmenuAt("filter", e.currentTarget)}
                onClick={(e) => openSubmenuAt("filter", e.currentTarget)}
              >
                <span className="cc-item-left">
                  <Contrast size={14.5} strokeWidth={1.7} />
                  <span>{tr("画面滤镜", "Display Filter")}</span>
                </span>
                <span className="cc-item-right">
                  <span className={`cc-mini-tag ${filterMode > 0 ? "accent" : ""}`}>
                    {getDisplayFilterPreset(filterMode)[isEn ? "en" : "zh"]}
                  </span>
                  <ChevronRight size={14} color="var(--text-3)" />
                </span>
              </button>

              <button
                className={`cc-item cc-branch ${submenu === "window" ? "active" : ""}`}
                onMouseEnter={(e) => scheduleSubmenuAt("window", e.currentTarget)}
                onClick={(e) => openSubmenuAt("window", e.currentTarget)}
              >
                <span className="cc-item-left">
                  <AppWindow size={14.5} strokeWidth={1.7} />
                  <span>{tr("窗口与比例", "Window & Scale")}</span>
                </span>
                <ChevronRight size={14} color="var(--text-3)" />
              </button>

              <div className="cc-divider" />

              <button
                className={`cc-item cc-branch ${submenu === "audio" ? "active" : ""}`}
                onMouseEnter={(e) => scheduleSubmenuAt("audio", e.currentTarget)}
                onClick={(e) => openSubmenuAt("audio", e.currentTarget)}
              >
                <span className="cc-item-left">
                  <Volume2 size={14.5} strokeWidth={1.7} />
                  <span>{tr("声音控制", "Audio")}</span>
                </span>
                <ChevronRight size={14} color="var(--text-3)" />
              </button>

              <button
                className={`cc-item cc-branch ${submenu === "security" ? "active" : ""}`}
                onMouseEnter={(e) => scheduleSubmenuAt("security", e.currentTarget)}
                onClick={(e) => openSubmenuAt("security", e.currentTarget)}
              >
                <span className="cc-item-left">
                  <Shield size={14.5} strokeWidth={1.7} />
                  <span>{tr("安全与防窥", "Security & Privacy")}</span>
                </span>
                <ChevronRight size={14} color="var(--text-3)" />
              </button>

              <button
                className={`cc-item cc-branch ${submenu === "peripheral" ? "active" : ""}`}
                onMouseEnter={(e) =>
                  scheduleSubmenuAt("peripheral", e.currentTarget)
                }
                onClick={(e) => openSubmenuAt("peripheral", e.currentTarget)}
              >
                <span className="cc-item-left">
                  <Gamepad2 size={14.5} strokeWidth={1.7} />
                  <span>{tr("键鼠与外设", "Input & Keys")}</span>
                </span>
                <ChevronRight size={14} color="var(--text-3)" />
              </button>

              <button
                className={`cc-item cc-branch ${submenu === "tools" ? "active" : ""}`}
                onMouseEnter={(e) => scheduleSubmenuAt("tools", e.currentTarget)}
                onClick={(e) => openSubmenuAt("tools", e.currentTarget)}
              >
                <span className="cc-item-left">
                  <Wrench size={14.5} strokeWidth={1.7} />
                  <span>{tr("快捷工具", "Quick Actions")}</span>
                </span>
                <ChevronRight size={14} color="var(--text-3)" />
              </button>

              <div className="cc-divider" />

              <button
                className="cc-item"
                onMouseEnter={() => scheduleSubmenuAt(null, null)}
                onClick={async () => {
                  setControlCenter(false);
                  await invoke("toggle_fullscreen");
                }}
              >
                <span className="cc-item-left">
                  {isFs ? (
                    <Minimize2 size={14.5} strokeWidth={1.7} />
                  ) : (
                    <Maximize2 size={14.5} strokeWidth={1.7} />
                  )}
                  <span>{isFs ? tr("退出全屏", "Exit Fullscreen") : tr("进入全屏", "Fullscreen")}</span>
                </span>
                <span className="cc-hint">{isMacClient ? "⌃⌘F" : "Ctrl+Alt+F"}</span>
              </button>

              <div className="cc-divider" />

              <button
                className="cc-item danger"
                onMouseEnter={() => scheduleSubmenuAt(null, null)}
                onClick={disconnect}
              >
                <span className="cc-item-left">
                  <LogOut size={14.5} strokeWidth={1.8} />
                  <span>{tr("断开连接", "Disconnect")}</span>
                </span>
              </button>
            </div>
            )}
          </div>
        </div>
      )}
    </div>
  );
}
