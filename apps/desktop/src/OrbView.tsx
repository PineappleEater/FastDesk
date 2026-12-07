import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import {
  Shield,
  Monitor,
  X,
  Volume2,
  VolumeX,
  SlidersHorizontal,
  ChevronRight,
  Image,
  AppWindow,
  Gamepad2,
  Wrench,
  Maximize2,
  Minimize2,
  LogOut,
  Check,
  Eye,
  Camera,
  Lock,
  Network,
  RefreshCw,
  Zap,
} from "lucide-react";
import type {
  BetterRouteEvent,
  KeymapMode,
  MouseMode,
  RouteCandidate,
  RouteKind,
  RouteSwitchedEvent,
  ScaleMode,
  StreamTelemetry,
} from "./types";

type SubmenuKey =
  | null
  | "network"
  | "screen"
  | "quality"
  | "window"
  | "audio"
  | "security"
  | "peripheral"
  | "tools";

const SUBMENU_HEIGHT: Record<Exclude<SubmenuKey, null>, number> = {
  network: 348,
  screen: 332,
  quality: 458,
  window: 396,
  audio: 112,
  security: 146,
  peripheral: 204,
  tools: 208,
};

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
  const [menuOpen, setMenuOpen] = useState(false);
  const [submenu, setSubmenu] = useState<SubmenuKey>(null);
  const [submenuTop, setSubmenuTop] = useState(0);
  const [tel, setTel] = useState<StreamTelemetry | null>(null);
  const [notice, setNotice] = useState("");
  const [reconfiguring, setReconfiguring] = useState(false);

  const [screenLabel, setScreenLabel] = useState("虚拟屏");
  const [resKey, setResKey] = useState<string>("2560x1600");
  const [dpiPct, setDpiPct] = useState<number>(125);
  const [dpiAvailable, setDpiAvailable] = useState<number[]>([
    100, 125, 150, 175, 200,
  ]);
  const [fps, setFps] = useState<number>(120);
  const [bitrateKbps, setBitrateKbps] = useState<number>(0);
  const [chroma444, setChroma444] = useState(true);
  const [virtualDisplay, setVirtualDisplay] = useState(true);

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
      const raw = Number(localStorage.getItem("fastdesk_hud_opacity"));
      if (Number.isFinite(raw) && raw >= 20 && raw <= 100) return Math.round(raw);
    } catch {}
    return 88;
  });

  const [muted, setMuted] = useState(false);
  const [hostMuted, setHostMuted] = useState(false);
  const [privacyScreen, setPrivacyScreen] = useState(true);
  const [autoLock, setAutoLock] = useState(false);
  const [readOnly, setReadOnly] = useState(false);

  const [mouseMode, setMouseMode] = useState<MouseMode>("free_absolute");
  const [keymapMode, setKeymapMode] = useState<KeymapMode>("office_smart");
  const [screenPx, setScreenPx] = useState<[number, number]>([2560, 1600]);
  const [isMacClient, setIsMacClient] = useState(true);

  // Live multi-route state & better-route upgrade prompt
  const [sessionRoutes, setSessionRoutes] = useState<RouteCandidate[]>([]);
  const [activeRouteKind, setActiveRouteKind] = useState<string>("");
  const [autoSwitchBetter, setAutoSwitchBetter] = useState(false);
  const [probingRoutes, setProbingRoutes] = useState(false);
  const [switchingRoute, setSwitchingRoute] = useState<string | null>(null);
  const [betterRouteOffer, setBetterRouteOffer] = useState<BetterRouteEvent | null>(
    null
  );

  const dragOrigin = useRef<{ x: number; y: number } | null>(null);
  const menuRef = useRef<HTMLDivElement | null>(null);
  const dpiFetched = useRef(false);
  const menuOpenRef = useRef(false);
  const betterOfferRef = useRef<BetterRouteEvent | null>(null);
  const dismissedOffers = useRef<Set<string>>(new Set());
  const showHudRef = useRef(showHud);
  const hudOpacityRef = useRef(hudOpacity);

  menuOpenRef.current = menuOpen;
  betterOfferRef.current = betterRouteOffer;
  showHudRef.current = showHud;
  hudOpacityRef.current = hudOpacity;

  async function syncOverlayBounds(isMenuOpen: boolean, hasOffer: boolean) {
    if (isMenuOpen) {
      await invoke("set_orb_expanded", {
        expanded: true,
        width: 0,
        height: 620,
      }).catch(() => {});
    } else if (hasOffer) {
      await invoke("set_orb_expanded", {
        expanded: true,
        width: 0,
        height: 112,
      }).catch(() => {});
    } else {
      await invoke("set_orb_expanded", {
        expanded: false,
        width: 0,
        height: 38,
      }).catch(() => {});
    }
  }

  async function refreshSessionRoutes(forceProbe = false) {
    if (probingRoutes && forceProbe) return;
    setProbingRoutes(true);
    try {
      const res = await invoke<{
        active_route_kind: string;
        auto_switch_better_route: boolean;
        routes: RouteCandidate[];
      }>("get_active_session_routes", { refresh: forceProbe });
      if (res) {
        setSessionRoutes(res.routes || []);
        setActiveRouteKind(res.active_route_kind || "");
        setAutoSwitchBetter(Boolean(res.auto_switch_better_route));
      }
    } catch {
      // ignore if session inactive
    } finally {
      setProbingRoutes(false);
    }
  }

  async function handleSwitchRoute(kind: RouteKind, label?: string) {
    if (switchingRoute || reconfiguring) return;
    setSwitchingRoute(kind);
    betterOfferRef.current = null;
    setBetterRouteOffer(null);
    invoke("set_topbar_hover", { hovered: false }).catch(() => {});
    if (!menuOpenRef.current) {
      await syncOverlayBounds(false, false);
    }
    flashNotice(`正在预热并切换至 ${label || kind}...`);
    try {
      const res = await invoke<{
        route_label: string;
        rtt_ms: number | null;
        bitrate_kbps?: number;
        seamless?: boolean;
      }>("switch_active_route", { routeKind: kind });
      setActiveRouteKind(kind);
      const rttTxt = res?.rtt_ms != null ? ` (${res.rtt_ms}ms)` : "";
      const mbpsTxt =
        res?.bitrate_kbps && res.bitrate_kbps > 0
          ? ` · ${Math.round(res.bitrate_kbps / 1000)}M`
          : "";
      flashNotice(
        res?.seamless
          ? `已无感切换至 ${res.route_label}${rttTxt}`
          : `已切换至 ${res?.route_label || label || kind}${rttTxt}${mbpsTxt}`
      );
      refreshSessionRoutes(false);
    } catch (e) {
      const msg = String(e);
      if (msg.includes("当前已在使用该链路")) {
        setActiveRouteKind(kind);
        flashNotice(`当前已处于 ${label || kind}`);
        refreshSessionRoutes(false);
      } else {
        flashNotice(`切换失败（原链路保持）：${msg}`);
      }
    } finally {
      setSwitchingRoute(null);
    }
  }

  async function handleToggleAutoSwitch(enabled: boolean, switchOfferNow?: BetterRouteEvent) {
    try {
      await invoke("set_auto_switch_better_route", { enabled });
      setAutoSwitchBetter(enabled);
      if (enabled && switchOfferNow) {
        await handleSwitchRoute(switchOfferNow.route_kind, switchOfferNow.route_label);
      } else {
        flashNotice(
          enabled
            ? "已开启：发现更优链路时自动热切换"
            : "已关闭自动切换：发现更优链路时弹出提示"
        );
      }
    } catch (e) {
      flashNotice(`设置失败: ${String(e)}`);
    }
  }

  async function dismissBetterRouteOffer() {
    if (betterRouteOffer) {
      dismissedOffers.current.add(betterRouteOffer.route_kind);
    }
    betterOfferRef.current = null;
    setBetterRouteOffer(null);
    invoke("set_topbar_hover", { hovered: false }).catch(() => {});
    await syncOverlayBounds(menuOpenRef.current, false);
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

    const t = setInterval(async () => {
      try {
        const res = await invoke<StreamTelemetry>("get_stream_telemetry");
        setTel(res);
        if (res.active) {
          setPrivacyScreen(res.privacy_screen);
          setVirtualDisplay(res.virtual_display);
          setScreenLabel(res.virtual_display ? "虚拟屏" : "物理屏");
          setAlwaysOnTop(res.always_on_top);
          setMiniMode(res.mini_mode);
          setReadOnly(res.read_only);
          setFsPinTopbar(res.fs_pin_topbar);
          if (typeof res.audio_muted === "boolean") setMuted(res.audio_muted);
          if (typeof res.host_muted === "boolean") setHostMuted(res.host_muted);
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
          if (res.target_fps > 0) setFps(res.target_fps);
          if (res.active_route_kind) setActiveRouteKind(res.active_route_kind);
          if (typeof res.auto_switch_better_route === "boolean") {
            setAutoSwitchBetter(res.auto_switch_better_route);
          }
          if (!dpiFetched.current) {
            dpiFetched.current = true;
            // Hydrate initial session preferences from Console launch config
            setChroma444(res.chroma.includes("4:4:4"));
            if (res.width > 0 && res.height > 0) {
              const candidate = `${res.width}x${res.height}`;
              const known = ["3840x2160", "2560x1600", "2560x1440", "1920x1200", "1920x1080"];
              setResKey(known.includes(candidate) ? candidate : "match");
            }
            if (typeof res.target_bitrate_kbps === "number" && res.target_bitrate_kbps > 0) {
              setBitrateKbps(res.target_bitrate_kbps);
            }
            setMouseMode(
              res.mouse_mode.toLowerCase().includes("locked")
                ? "locked_relative"
                : "free_absolute"
            );
            setKeymapMode(
              res.keymap_mode.toLowerCase().includes("passthrough")
                ? "passthrough"
                : "office_smart"
            );
            refreshRemoteDpi();
            refreshSessionRoutes(false);
            invoke("set_hud_prefs", {
              showHud: showHudRef.current,
              opacity: hudOpacityRef.current / 100,
            }).catch(() => {});
          }
        } else {
          if (dpiFetched.current || menuOpenRef.current || betterOfferRef.current) {
            dpiFetched.current = false;
            dismissedOffers.current.clear();
            menuOpenRef.current = false;
            betterOfferRef.current = null;
            setMenuOpen(false);
            setSubmenu(null);
            setBetterRouteOffer(null);
            setSwitchingRoute(null);
            setReconfiguring(false);
            setProbingRoutes(false);
            setResKey("2560x1600");
            setBitrateKbps(0);
            setDpiPct(125);
            setDpiAvailable([100, 125, 150, 175, 200]);
            setNotice("");
            setSessionRoutes([]);
            setActiveRouteKind("");
            invoke("set_topbar_hover", { hovered: false }).catch(() => {});
            syncOverlayBounds(false, false);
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
      if (!menuOpenRef.current) {
        syncOverlayBounds(false, true);
      }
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
      invoke("set_topbar_hover", { hovered: false }).catch(() => {});
      setActiveRouteKind(info.route_kind);
      if (info.bitrate_kbps && info.bitrate_kbps > 0) {
        setBitrateKbps(info.bitrate_kbps);
      }
      if (!menuOpenRef.current) {
        syncOverlayBounds(false, false);
      }
      if (info.auto_triggered) {
        const rttTxt = info.rtt_ms != null ? ` (${info.rtt_ms}ms)` : "";
        flashNotice(
          info.seamless
            ? `已无感升级至 ${info.route_label}${rttTxt}`
            : `已自动切换至 ${info.route_label}${rttTxt}`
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

    return () => {
      clearInterval(t);
      if (unlistenBetter) unlistenBetter();
      if (unlistenSwitched) unlistenSwitched();
      if (unlistenAuto) unlistenAuto();
    };
  }, []);

  // Keep Orb menu state & overlay bounds synchronized when native window enters/exits fullscreen
  useEffect(() => {
    if (!tel?.active) return;
    if (menuOpenRef.current) {
      menuOpenRef.current = false;
      setMenuOpen(false);
      setSubmenu(null);
    }
    syncOverlayBounds(false, Boolean(betterOfferRef.current));
  }, [tel?.is_fullscreen]);

  async function setControlCenter(
    open: boolean,
    initialSubmenu: SubmenuKey = null
  ) {
    menuOpenRef.current = open;
    setMenuOpen(open);
    setSubmenu(open ? initialSubmenu : null);
    if (open) {
      setSubmenuTop(0);
      refreshRemoteDpi();
      refreshSessionRoutes(initialSubmenu === "network");
    }
    await syncOverlayBounds(open, !open && Boolean(betterOfferRef.current));
  }

  function openSubmenuAt(key: Exclude<SubmenuKey, null>, el: HTMLElement) {
    const maxBottom = 560;
    const h = SUBMENU_HEIGHT[key];
    const desired = Math.max(0, el.offsetTop - 4);
    const clamped = Math.max(0, Math.min(desired, maxBottom - h));
    setSubmenuTop(clamped);
    setSubmenu(key);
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
    const clamped = Math.max(20, Math.min(100, Math.round(nextPct)));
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
  }) {
    const prev = { chroma444, virtualDisplay, privacyScreen, showHud, muted, mouseMode, keymapMode };
    const nextChroma = patch.chroma444 ?? chroma444;
    const nextV = patch.virtualDisplay ?? virtualDisplay;
    const nextP = patch.privacyScreen ?? privacyScreen;
    const nextHud = patch.showHud ?? showHud;
    const nextMuted = patch.audioMuted ?? muted;
    const nextM = patch.mouseMode ?? mouseMode;
    const nextK = patch.keymapMode ?? keymapMode;
    setChroma444(nextChroma);
    setVirtualDisplay(nextV);
    setPrivacyScreen(nextP);
    setShowHud(nextHud);
    setMuted(nextMuted);
    setMouseMode(nextM);
    setKeymapMode(nextK);
    try {
      await invoke("update_stream_options", {
        keymapMode: nextK,
        mouseMode: nextM,
        privacyScreen: nextP,
        virtualDisplay: nextV,
        chroma444: nextChroma,
        showHud: nextHud,
        audioMuted: nextMuted,
      });
    } catch (e) {
      setChroma444(prev.chroma444);
      setVirtualDisplay(prev.virtualDisplay);
      setPrivacyScreen(prev.privacyScreen);
      setShowHud(prev.showHud);
      setMuted(prev.muted);
      setMouseMode(prev.mouseMode);
      setKeymapMode(prev.keymapMode);
      flashNotice(`设置失败: ${String(e)}`);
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
      setScaleMode(prev.scaleMode);
      setAlwaysOnTop(prev.alwaysOnTop);
      setMiniMode(prev.miniMode);
      setReadOnly(prev.readOnly);
      setFsPinTopbar(prev.fsPinTopbar);
      setHostMuted(prev.hostMuted);
      setAutoLock(prev.autoLock);
      flashNotice(`操作失败: ${String(e)}`);
    }
  }

  async function applyStreamReconfigure(patch: {
    res?: string;
    fpsVal?: number;
    bitrateVal?: number;
    chroma?: boolean;
    virt?: boolean;
  }) {
    if (reconfiguring) return;
    const prev = { resKey, fps, bitrateKbps, chroma444, virtualDisplay, screenLabel };
    const targetRes = patch.res ?? resKey;
    const targetFps = patch.fpsVal ?? fps;
    const targetBitrate = patch.bitrateVal ?? bitrateKbps;
    const targetChroma = patch.chroma ?? chroma444;
    const targetVirt = patch.virt ?? virtualDisplay;

    setResKey(targetRes);
    setFps(targetFps);
    setBitrateKbps(targetBitrate);
    setChroma444(targetChroma);
    setVirtualDisplay(targetVirt);
    setScreenLabel(targetVirt ? "虚拟屏" : "物理屏");
    setReconfiguring(true);

    let w = 0;
    let h = 0;
    if (targetRes !== "match") {
      const parts = targetRes.split("x").map(Number);
      w = parts[0] || 2560;
      h = parts[1] || 1600;
    }

    try {
      await invoke("reconfigure_stream", {
        width: w,
        height: h,
        fps: targetFps,
        bitrateKbps: targetBitrate,
        chroma444: targetChroma,
        virtualDisplay: targetVirt,
      });
      flashNotice(
        `已切换 ${targetRes === "match" ? "本机全屏" : targetRes} · ${targetFps}Hz`
      );
    } catch (e) {
      setResKey(prev.resKey);
      setFps(prev.fps);
      setBitrateKbps(prev.bitrateKbps);
      setChroma444(prev.chroma444);
      setVirtualDisplay(prev.virtualDisplay);
      setScreenLabel(prev.screenLabel);
      flashNotice(`切换失败: ${String(e)}`);
    } finally {
      setReconfiguring(false);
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
      flashNotice(`远端缩放已设为 ${percent}%`);
    } catch (e) {
      setDpiPct(prev);
      flashNotice(`缩放修改失败: ${String(e)}`);
    }
  }

  async function disconnect() {
    setMenuOpen(false);
    setSubmenu(null);
    await invoke("close_stream_window");
  }

  function onDragStart(e: React.MouseEvent) {
    if (e.button !== 0 || tel?.is_fullscreen) return;
    dragOrigin.current = { x: e.screenX, y: e.screenY };
    const onMove = (ev: MouseEvent) => {
      if (!dragOrigin.current) return;
      const dx = ev.screenX - dragOrigin.current.x;
      const dy = ev.screenY - dragOrigin.current.y;
      if (dx !== 0 || dy !== 0) {
        dragOrigin.current = { x: ev.screenX, y: ev.screenY };
        invoke("move_stream_window", { dx, dy });
      }
    };
    const onUp = () => {
      dragOrigin.current = null;
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
    };
    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
  }

  const isFs = Boolean(tel?.is_fullscreen);
  const activeResDisplay =
    tel?.width && tel?.height ? `${tel.width}×${tel.height}` : resKey;
  const isRelayLink = tel?.link_mode === "relay" || activeRouteKind === "p2p_relay";
  const topbarRouteBadge = (() => {
    const rk = tel?.active_route_kind || activeRouteKind;
    const lm = tel?.link_mode || "";
    if (rk === "lan_direct") {
      return "UDP LAN · 局域网";
    }
    if (rk === "p2p_direct") {
      if (lm === "relay") return "UDP Relay · P2P中继";
      if (lm === "lan") return "UDP P2P · 局域网";
      return "UDP P2P · 直连";
    }
    if (rk === "tailscale") {
      if (lm === "relay") return "UDP Relay · DERP中继";
      if (lm === "lan") return "UDP Tailscale · 局域网";
      return "UDP Tailscale · 直连";
    }
    if (rk === "p2p_relay" || lm === "relay") {
      return "UDP Relay · 加密中继";
    }
    if (tel?.active_route_label && tel.active_route_label.trim().length > 0) {
      return `UDP · ${tel.active_route_label.trim()}`;
    }
    return lm === "lan" ? "UDP LAN · 局域网" : "UDP P2P · 直连";
  })();
  const topbarRttText = tel?.active_rtt_ms != null ? `${tel.active_rtt_ms}ms` : "--ms";
  const scalePills = dpiAvailable.length > 0 ? dpiAvailable : [100, 125, 150, 175, 200];

  // Never render stale topbar chrome when no remote session is active (prevents orphaned ghost bar)
  if (!tel || !tel.active) {
    return null;
  }

  return (
    <div className="stream-overlay-root">
      {/* Unified 38px Window Toolbar / Centered Floating Fullscreen Capsule */}
      <div
        className={`stream-topbar ${isFs ? "fs-capsule" : ""}`}
        onMouseEnter={() =>
          invoke("set_topbar_hover", { hovered: true }).catch(() => {})
        }
        onMouseLeave={() =>
          invoke("set_topbar_hover", { hovered: false }).catch(() => {})
        }
      >
        <div className="topbar-left">
          <span className="topbar-host">{tel?.host_name || "LAPTOP"}</span>

          <div className="topbar-vdiv" />

          <button
            className={`topbar-display-pill ${
              menuOpen && submenu === "screen" ? "active" : ""
            }`}
            title="调整远端分辨率、缩放百分比与输出屏"
            onClick={() =>
              menuOpen && submenu === "screen"
                ? setControlCenter(false)
                : setControlCenter(true, "screen")
            }
          >
            <Monitor size={12.5} strokeWidth={1.75} />
            <span className="fd-mono topbar-pill-text">
              <span className="topbar-pill-extra">{screenLabel} · </span>
              {activeResDisplay}
              <span className="topbar-pill-extra"> · {dpiPct}%</span>
            </span>
          </button>

          {readOnly && (
            <button
              className="topbar-link-pill readonly"
              style={{ border: "none", cursor: "pointer" }}
              title="点击关闭只读模式"
              onClick={() => pushWindowOptions({ readOnly: false })}
            >
              只读
            </button>
          )}
        </div>

        <div className="topbar-drag-fill" onMouseDown={onDragStart}>
          {notice || reconfiguring || switchingRoute || tel?.last_shortcut ? (
            <span className="topbar-shortcut-flash">
              {switchingRoute
                ? "正在后台预热并切换链路..."
                : reconfiguring
                ? "正在重协商画面..."
                : notice || tel?.last_shortcut}
            </span>
          ) : (
            <button
              className={`topbar-status-mid topbar-route-trigger ${
                isRelayLink ? "relay" : ""
              } ${menuOpen && submenu === "network" ? "active" : ""}`}
              title="点击查看全部链路延迟并实时切换"
              onMouseDown={(e) => e.stopPropagation()}
              onClick={() =>
                menuOpen && submenu === "network"
                  ? setControlCenter(false)
                  : setControlCenter(true, "network")
              }
            >
              <SignalBarsIcon relay={isRelayLink} />
              <span className="topbar-route-label">{topbarRouteBadge}</span>
              <span className="topbar-rtt-slot fd-mono">{topbarRttText}</span>
              <span className="topbar-time-slot fd-mono">
                {formatDuration(tel?.elapsed_secs ?? 0)}
              </span>
            </button>
          )}
        </div>

        <div className="topbar-right">
          <button
            className={`topbar-icon-btn ${privacyScreen ? "active" : ""}`}
            title={privacyScreen ? "防窥隐私屏已开启" : "开启防窥隐私屏"}
            onClick={() => pushStreamOptions({ privacyScreen: !privacyScreen })}
          >
            <Shield size={14} strokeWidth={1.75} />
          </button>

          <button
            className={`topbar-icon-btn ${muted ? "active" : ""}`}
            title={muted ? "取消本地声音静音" : "静音远端输出声音"}
            onClick={() => pushStreamOptions({ audioMuted: !muted })}
          >
            {muted ? <VolumeX size={14.5} /> : <Volume2 size={14.5} />}
          </button>

          {(tel?.mini_mode || miniMode) ? (
            <button
              className="topbar-icon-btn active"
              title="退出小窗模式，恢复标准窗口"
              onClick={() => pushWindowOptions({ miniMode: false })}
            >
              <Maximize2 size={14} />
            </button>
          ) : (
            <button
              className="topbar-icon-btn"
              title={
                isFs
                  ? `退出全屏 (${isMacClient ? "⌃⌘F" : "Ctrl+Alt+F"})`
                  : `进入全屏 (${isMacClient ? "⌃⌘F" : "Ctrl+Alt+F"})`
              }
              onClick={() => invoke("toggle_fullscreen")}
            >
              {isFs ? <Minimize2 size={14} /> : <Maximize2 size={14} />}
            </button>
          )}

          <button
            className={`topbar-cc-btn ${menuOpen ? "open" : ""}`}
            onClick={() => setControlCenter(!menuOpen)}
          >
            <SlidersHorizontal size={13} />
            <span className="topbar-cc-label">控制中心</span>
          </button>

          {isFs && (
            <button
              className="topbar-icon-btn"
              title="退出远控"
              onClick={disconnect}
            >
              <X size={14} />
            </button>
          )}
        </div>
      </div>

      {/* Better-Route Recovery Upgrade Banner (shown when faster LAN/P2P/Direct becomes available) */}
      {!menuOpen && betterRouteOffer && (
        <div
          className="route-upgrade-wrap"
          onMouseEnter={() =>
            invoke("set_topbar_hover", { hovered: true }).catch(() => {})
          }
          onMouseLeave={() =>
            invoke("set_topbar_hover", { hovered: false }).catch(() => {})
          }
        >
          <div className="route-upgrade-banner">
            <div className="route-upgrade-info">
              <span className="route-upgrade-dot" />
              <div className="route-upgrade-copy">
                <span className="route-upgrade-title">
                  发现更优链路：
                  <strong>
                    {betterRouteOffer.route_label}
                    {betterRouteOffer.rtt_ms != null
                      ? ` · ${betterRouteOffer.rtt_ms}ms`
                      : ""}
                  </strong>
                </span>
                <span className="route-upgrade-sub fd-mono">
                  当前 {betterRouteOffer.current_label}
                  {betterRouteOffer.current_rtt_ms != null
                    ? ` ${betterRouteOffer.current_rtt_ms}ms`
                    : ""}
                </span>
              </div>
            </div>
            <div className="route-upgrade-actions">
              <button
                className="route-upgrade-btn primary"
                disabled={Boolean(switchingRoute)}
                onClick={() =>
                  handleSwitchRoute(
                    betterRouteOffer.route_kind,
                    betterRouteOffer.route_label
                  )
                }
              >
                <Zap size={11.5} />
                <span>立即切换</span>
              </button>
              <button
                className="route-upgrade-btn"
                disabled={Boolean(switchingRoute)}
                title="开启自动切换并立即升级到该链路"
                onClick={() => handleToggleAutoSwitch(true, betterRouteOffer)}
              >
                <span>自动切换</span>
              </button>
              <button
                className="route-upgrade-close"
                title="本次会话暂不提示该链路"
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
        <div className="cc-backdrop" onClick={() => setControlCenter(false)}>
          <div
            className={`cc-menu-wrap ${isFs ? "fs-wrap" : ""}`}
            onClick={(e) => e.stopPropagation()}
          >
            {/* Left Cascading Submenu anchored accurately to hovered item Y */}
            {submenu === "network" && (
              <div
                className="cc-submenu cc-submenu-wide"
                style={{ ["--sub-top" as string]: `${submenuTop}px` }}
                key="network"
              >
                <div className="cc-section-head-row">
                  <span className="cc-section-label" style={{ padding: 0 }}>
                    实时链路热切换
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
                    <span>{probingRoutes ? "测速中" : "测速"}</span>
                  </button>
                </div>

                {sessionRoutes.length === 0 ? (
                  <div className="cc-route-empty">正在读取可用候选链路...</div>
                ) : (
                  sessionRoutes.map((r) => {
                    const isCurrent = activeRouteKind === r.kind;
                    const isBusy = switchingRoute === r.kind;
                    return (
                      <button
                        key={r.id}
                        className={`cc-route-item ${isCurrent ? "active" : ""} ${
                          !r.available ? "disabled" : ""
                        }`}
                        disabled={!r.available || isCurrent || Boolean(switchingRoute)}
                        onClick={async () => {
                          betterOfferRef.current = null;
                          setBetterRouteOffer(null);
                          await setControlCenter(false);
                          handleSwitchRoute(r.kind, r.label);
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
                            <span className="cc-route-name">{r.label}</span>
                            <span className="cc-route-detail">{r.detail}</span>
                          </div>
                        </div>
                        <div className="cc-route-right">
                          <span className="fd-mono cc-route-rtt">
                            {isBusy
                              ? "切换中"
                              : !r.available
                              ? "不可用"
                              : r.rtt_ms != null
                              ? `${r.rtt_ms}ms`
                              : "可用"}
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
                  onClick={() => handleToggleAutoSwitch(!autoSwitchBetter)}
                >
                  <span>发现更优链路时自动切换</span>
                  {autoSwitchBetter && <Check size={13.5} />}
                </button>
              </div>
            )}

            {submenu === "screen" && (
              <div
                className="cc-submenu"
                style={{ ["--sub-top" as string]: `${submenuTop}px` }}
                key="screen"
              >
                <div className="cc-section-label">远端分辨率</div>
                {[
                  ["match", `匹配本机全屏 (${screenPx[0]}×${screenPx[1]})`],
                  ["3840x2160", "3840×2160 (4K UHD)"],
                  ["2560x1600", "2560×1600 (16:10)"],
                  ["2560x1440", "2560×1440 (2K QHD)"],
                  ["1920x1080", "1920×1080 (1080P)"],
                ].map(([val, label]) => (
                  <button
                    key={val}
                    className="cc-item"
                    onClick={() => {
                      applyStreamReconfigure({ res: val });
                      setControlCenter(false);
                    }}
                  >
                    <span>{label}</span>
                    {resKey === val && <Check size={13.5} />}
                  </button>
                ))}

                <div className="cc-divider" />
                <div className="cc-section-label">Windows 系统缩放 (DPI)</div>
                <div className="cc-pill-row">
                  {scalePills.map((pct) => (
                    <button
                      key={pct}
                      className={`cc-pill-btn fd-mono ${
                        dpiPct === pct ? "active" : ""
                      }`}
                      onClick={() => applyRemoteDpi(pct)}
                    >
                      {pct}%
                    </button>
                  ))}
                </div>

                <div className="cc-divider" />
                <div className="cc-section-label">显示输出</div>
                <button
                  className="cc-item"
                  onClick={() => applyStreamReconfigure({ virt: true })}
                >
                  <span>独立虚拟显示器</span>
                  {virtualDisplay && <Check size={13.5} />}
                </button>
                <button
                  className="cc-item"
                  onClick={() => applyStreamReconfigure({ virt: false })}
                >
                  <span>远端物理显示器</span>
                  {!virtualDisplay && <Check size={13.5} />}
                </button>
              </div>
            )}

            {submenu === "quality" && (
              <div
                className="cc-submenu"
                style={{ ["--sub-top" as string]: `${submenuTop}px` }}
                key="quality"
              >
                <div className="cc-section-label">色彩采样</div>
                <button
                  className="cc-item"
                  onClick={() => applyStreamReconfigure({ chroma: true })}
                >
                  <span>4:4:4 原生色度 (10-bit)</span>
                  {chroma444 && <Check size={13.5} />}
                </button>
                <button
                  className="cc-item"
                  onClick={() => applyStreamReconfigure({ chroma: false })}
                >
                  <span>4:2:0 标准色度</span>
                  {!chroma444 && <Check size={13.5} />}
                </button>

                <div className="cc-divider" />
                <div className="cc-section-label">刷新率</div>
                <div className="cc-pill-row cols-3">
                  {[120, 60, 30].map((hz) => (
                    <button
                      key={hz}
                      className={`cc-pill-btn fd-mono ${
                        fps === hz ? "active" : ""
                      }`}
                      onClick={() => applyStreamReconfigure({ fpsVal: hz })}
                    >
                      {hz} Hz
                    </button>
                  ))}
                </div>

                <div className="cc-divider" />
                <div className="cc-section-label">目标码率上限</div>
                {[
                  [0, "自动（直连 160M / 中继 20M）"],
                  [200000, "200 Mbps（无损极限）"],
                  [160000, "160 Mbps（推荐 4:4:4）"],
                  [120000, "120 Mbps"],
                  [80000, "80 Mbps"],
                  [40000, "40 Mbps"],
                  [20000, "20 Mbps"],
                ].map(([kbps, lbl]) => (
                  <button
                    key={String(kbps)}
                    className="cc-item"
                    onClick={() =>
                      applyStreamReconfigure({ bitrateVal: Number(kbps) })
                    }
                  >
                    <span>{lbl}</span>
                    {bitrateKbps === Number(kbps) && <Check size={13.5} />}
                  </button>
                ))}
              </div>
            )}

            {submenu === "window" && (
              <div
                className="cc-submenu"
                style={{ ["--sub-top" as string]: `${submenuTop}px` }}
                key="window"
              >
                <div className="cc-section-label">画面比例</div>
                {(
                  [
                    ["fit", "等比完整适应窗口"],
                    ["actual", "1:1 原始像素不缩放"],
                    ["fill", "铺满窗口裁剪黑边"],
                  ] as [ScaleMode, string][]
                ).map(([m, label]) => (
                  <button
                    key={m}
                    className="cc-item"
                    onClick={() => pushWindowOptions({ scaleMode: m })}
                  >
                    <span>{label}</span>
                    {scaleMode === m && <Check size={13.5} />}
                  </button>
                ))}

                <div className="cc-divider" />
                <div className="cc-section-label">全屏与悬浮行为</div>
                <button
                  className="cc-item"
                  onClick={() =>
                    pushWindowOptions({ fsPinTopbar: !fsPinTopbar })
                  }
                >
                  <span>全屏时顶栏触顶自动滑出</span>
                  {!fsPinTopbar && <Check size={13.5} />}
                </button>
                <button
                  className="cc-item"
                  onClick={() =>
                    pushWindowOptions({ alwaysOnTop: !alwaysOnTop })
                  }
                >
                  <span>窗口始终置顶</span>
                  {alwaysOnTop && <Check size={13.5} />}
                </button>
                <button
                  className="cc-item"
                  onClick={() => pushWindowOptions({ miniMode: !miniMode })}
                >
                  <span>小窗监控模式 (520×340)</span>
                  {miniMode && <Check size={13.5} />}
                </button>
                <button
                  className="cc-item"
                  onClick={toggleShowHud}
                >
                  <span>右下角实时性能浮窗 (HUD)</span>
                  {showHud && <Check size={13.5} />}
                </button>
                <div className={`cc-slider-row ${showHud ? "" : "dimmed"}`}>
                  <div className="cc-slider-head">
                    <span>浮窗透明度</span>
                    <span className="cc-slider-val">{hudOpacity}%</span>
                  </div>
                  <input
                    type="range"
                    className="cc-range"
                    min={20}
                    max={100}
                    step={5}
                    value={hudOpacity}
                    onChange={(e) => handleHudOpacityChange(Number(e.target.value))}
                  />
                </div>
              </div>
            )}

            {submenu === "audio" && (
              <div
                className="cc-submenu"
                style={{ ["--sub-top" as string]: `${submenuTop}px` }}
                key="audio"
              >
                <button
                  className="cc-item"
                  onClick={() => pushStreamOptions({ audioMuted: !muted })}
                >
                  <span>本地播放静音</span>
                  {muted && <Check size={13.5} />}
                </button>
                <button
                  className="cc-item"
                  onClick={() => pushWindowOptions({ hostMuted: !hostMuted })}
                >
                  <span>远端扬声器静音</span>
                  {hostMuted && <Check size={13.5} />}
                </button>
              </div>
            )}

            {submenu === "security" && (
              <div
                className="cc-submenu"
                style={{ ["--sub-top" as string]: `${submenuTop}px` }}
                key="security"
              >
                <button
                  className="cc-item"
                  onClick={() =>
                    pushStreamOptions({ privacyScreen: !privacyScreen })
                  }
                >
                  <span>远端屏幕防窥（关闭物理显示）</span>
                  {privacyScreen && <Check size={13.5} />}
                </button>
                <button
                  className="cc-item"
                  onClick={() => pushWindowOptions({ autoLock: !autoLock })}
                >
                  <span>断开连接后自动锁屏</span>
                  {autoLock && <Check size={13.5} />}
                </button>
                <button
                  className="cc-item"
                  onClick={() => pushWindowOptions({ readOnly: !readOnly })}
                >
                  <span>只读模式</span>
                  {readOnly && <Check size={13.5} />}
                </button>
              </div>
            )}

            {submenu === "peripheral" && (
              <div
                className="cc-submenu"
                style={{ ["--sub-top" as string]: `${submenuTop}px` }}
                key="peripheral"
              >
                <div className="cc-section-label">鼠标模式</div>
                <button
                  className="cc-item"
                  onClick={() =>
                    pushStreamOptions({ mouseMode: "free_absolute" })
                  }
                >
                  <span>自由绝对鼠标（不锁定光标）</span>
                  {mouseMode === "free_absolute" && <Check size={13.5} />}
                </button>
                <button
                  className="cc-item"
                  onClick={() =>
                    pushStreamOptions({ mouseMode: "locked_relative" })
                  }
                >
                  <span>相对锁定（3D 视角）</span>
                  {mouseMode === "locked_relative" && <Check size={13.5} />}
                </button>

                <div className="cc-divider" />
                <div className="cc-section-label">跨系统快捷键</div>
                <button
                  className="cc-item"
                  onClick={() =>
                    pushStreamOptions({ keymapMode: "office_smart" })
                  }
                >
                  <span>办公智能 (Cmd↔Ctrl · 终端直通)</span>
                  {keymapMode === "office_smart" && <Check size={13.5} />}
                </button>
                <button
                  className="cc-item"
                  onClick={() =>
                    pushStreamOptions({ keymapMode: "passthrough" })
                  }
                >
                  <span>物理键位直通</span>
                  {keymapMode === "passthrough" && <Check size={13.5} />}
                </button>
              </div>
            )}

            {submenu === "tools" && (
              <div
                className="cc-submenu"
                style={{ ["--sub-top" as string]: `${submenuTop}px` }}
                key="tools"
              >
                <button
                  className="cc-item"
                  onClick={async () => {
                    await invoke("send_special_combo", { combo: "cad" });
                    setControlCenter(false);
                    flashNotice("已发送 Ctrl+Alt+Del");
                  }}
                >
                  <span className="cc-item-left">
                    <Shield size={13.5} />
                    <span>发送 Ctrl+Alt+Del</span>
                  </span>
                </button>
                <button
                  className="cc-item"
                  onClick={async () => {
                    await invoke("send_special_combo", { combo: "taskmgr" });
                    setControlCenter(false);
                    flashNotice("已打开远端任务管理器");
                  }}
                >
                  <span className="cc-item-left">
                    <SlidersHorizontal size={13.5} />
                    <span>打开任务管理器</span>
                  </span>
                </button>
                <button
                  className="cc-item"
                  onClick={async () => {
                    await invoke("send_special_combo", { combo: "show_desktop" });
                    setControlCenter(false);
                  }}
                >
                  <span className="cc-item-left">
                    <Monitor size={13.5} />
                    <span>返回远端桌面 (Win+D)</span>
                  </span>
                </button>
                <div className="cc-divider" />
                <button
                  className="cc-item"
                  onClick={async () => {
                    setControlCenter(false);
                    try {
                      const path = await invoke<string>("capture_remote_screenshot");
                      flashNotice(`已截屏并复制：${path.split(/[/\\]/).pop()}`);
                    } catch (e) {
                      flashNotice(`截屏失败: ${String(e)}`);
                    }
                  }}
                >
                  <span className="cc-item-left">
                    <Camera size={13.5} />
                    <span>存储屏幕快照到桌面</span>
                  </span>
                </button>
                <button
                  className="cc-item"
                  onClick={async () => {
                    await invoke("send_special_combo", { combo: "lock" });
                    setControlCenter(false);
                    flashNotice("已锁定远端系统");
                  }}
                >
                  <span className="cc-item-left">
                    <Lock size={13.5} />
                    <span>立即锁定远端电脑</span>
                  </span>
                </button>
              </div>
            )}

            {/* Main Frosted Glass Control Center Menu */}
            <div className="cc-menu" ref={menuRef}>
              <button
                className={`cc-item ${submenu === "network" ? "active" : ""}`}
                onMouseEnter={(e) => {
                  openSubmenuAt("network", e.currentTarget);
                  if (sessionRoutes.length === 0) refreshSessionRoutes(false);
                }}
                onClick={(e) => {
                  openSubmenuAt("network", e.currentTarget);
                  refreshSessionRoutes(true);
                }}
              >
                <span className="cc-item-left">
                  <Network size={14.5} strokeWidth={1.7} />
                  <span>网络链路</span>
                </span>
                <span className="cc-item-right">
                  <span className={`cc-mini-tag ${isRelayLink ? "relay" : ""}`}>
                    {topbarRouteBadge}
                  </span>
                  <ChevronRight size={14} color="var(--text-3)" />
                </span>
              </button>

              <button
                className={`cc-item ${submenu === "screen" ? "active" : ""}`}
                onMouseEnter={(e) => openSubmenuAt("screen", e.currentTarget)}
                onClick={(e) => openSubmenuAt("screen", e.currentTarget)}
              >
                <span className="cc-item-left">
                  <Monitor size={14.5} strokeWidth={1.7} />
                  <span>分辨率与缩放 ({dpiPct}%)</span>
                </span>
                <ChevronRight size={14} color="var(--text-3)" />
              </button>

              <button
                className={`cc-item ${submenu === "quality" ? "active" : ""}`}
                onMouseEnter={(e) => openSubmenuAt("quality", e.currentTarget)}
                onClick={(e) => openSubmenuAt("quality", e.currentTarget)}
              >
                <span className="cc-item-left">
                  <Image size={14.5} strokeWidth={1.7} />
                  <span>画质 · 帧率 · 码率</span>
                </span>
                <ChevronRight size={14} color="var(--text-3)" />
              </button>

              <button
                className={`cc-item ${submenu === "window" ? "active" : ""}`}
                onMouseEnter={(e) => openSubmenuAt("window", e.currentTarget)}
                onClick={(e) => openSubmenuAt("window", e.currentTarget)}
              >
                <span className="cc-item-left">
                  <AppWindow size={14.5} strokeWidth={1.7} />
                  <span>窗口与画面比例</span>
                </span>
                <ChevronRight size={14} color="var(--text-3)" />
              </button>

              <div className="cc-divider" />

              <button
                className={`cc-item ${submenu === "audio" ? "active" : ""}`}
                onMouseEnter={(e) => openSubmenuAt("audio", e.currentTarget)}
                onClick={(e) => openSubmenuAt("audio", e.currentTarget)}
              >
                <span className="cc-item-left">
                  <Volume2 size={14.5} strokeWidth={1.7} />
                  <span>声音控制</span>
                </span>
                <ChevronRight size={14} color="var(--text-3)" />
              </button>

              <button
                className={`cc-item ${submenu === "security" ? "active" : ""}`}
                onMouseEnter={(e) => openSubmenuAt("security", e.currentTarget)}
                onClick={(e) => openSubmenuAt("security", e.currentTarget)}
              >
                <span className="cc-item-left">
                  <Shield size={14.5} strokeWidth={1.7} />
                  <span>安全与防窥</span>
                </span>
                <ChevronRight size={14} color="var(--text-3)" />
              </button>

              <button
                className={`cc-item ${submenu === "peripheral" ? "active" : ""}`}
                onMouseEnter={(e) =>
                  openSubmenuAt("peripheral", e.currentTarget)
                }
                onClick={(e) => openSubmenuAt("peripheral", e.currentTarget)}
              >
                <span className="cc-item-left">
                  <Gamepad2 size={14.5} strokeWidth={1.7} />
                  <span>键鼠与外设</span>
                </span>
                <ChevronRight size={14} color="var(--text-3)" />
              </button>

              <button
                className={`cc-item ${submenu === "tools" ? "active" : ""}`}
                onMouseEnter={(e) => openSubmenuAt("tools", e.currentTarget)}
                onClick={(e) => openSubmenuAt("tools", e.currentTarget)}
              >
                <span className="cc-item-left">
                  <Wrench size={14.5} strokeWidth={1.7} />
                  <span>快捷工具</span>
                </span>
                <ChevronRight size={14} color="var(--text-3)" />
              </button>

              <button
                className="cc-item"
                onMouseEnter={() => setSubmenu(null)}
                onClick={() => pushWindowOptions({ readOnly: !readOnly })}
              >
                <span className="cc-item-left">
                  <Eye size={14.5} strokeWidth={1.7} />
                  <span>{readOnly ? "关闭只读模式" : "开启只读观看"}</span>
                </span>
                {readOnly && <Check size={13.5} />}
              </button>

              <div className="cc-divider" />

              <button
                className="cc-item"
                onMouseEnter={() => setSubmenu(null)}
                onClick={async () => {
                  await setControlCenter(false);
                  await invoke("toggle_fullscreen");
                }}
              >
                <span className="cc-item-left">
                  {isFs ? (
                    <Minimize2 size={14.5} strokeWidth={1.7} />
                  ) : (
                    <Maximize2 size={14.5} strokeWidth={1.7} />
                  )}
                  <span>{isFs ? "退出全屏" : "进入全屏"}</span>
                </span>
                <span className="cc-hint">{isMacClient ? "⌃⌘F" : "Ctrl+Alt+F"}</span>
              </button>

              <div className="cc-divider" />

              <button
                className="cc-item danger"
                onMouseEnter={() => setSubmenu(null)}
                onClick={disconnect}
              >
                <span className="cc-item-left">
                  <LogOut size={14.5} strokeWidth={1.8} />
                  <span>退出远控</span>
                </span>
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
